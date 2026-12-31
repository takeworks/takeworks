//! The rows of layers over the main track: what lies on top of what, and what is hidden, silent or locked.
//!
//! Rows are never made or removed by themselves. There are as many as the layers need, so a row that is empty is gone,
//! and one is added when two layers of the same row would be seen at the same time.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::{Item, Order, Placed, Refused, Timeline, Track};

/// What changes about a track or a row of layers. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RowLook {
    /// Whether nothing of it is seen.
    pub hidden: Option<bool>,
    /// Whether nothing of it is heard.
    pub silent: Option<bool>,
    /// Whether nothing on it can be changed.
    pub locked: Option<bool>,
}

fn time(item: &Item) -> Range<u32> {
    item.start..item.start + item.length
}

fn is_together(a: &Item, b: &Item) -> bool {
    time(a).start < time(b).end && time(b).start < time(a).end
}

impl Timeline {
    /// Gives rows to the texts of an older version. The one that came later in the list lay on top.
    #[must_use]
    pub fn with_rows(mut self) -> Self {
        self.settle(&[]);
        self
    }

    fn on_rows(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| item.track == Track::Layer)
    }

    fn top_row(&self) -> u32 {
        self.on_rows().map(|item| item.row).max().unwrap_or(0)
    }

    fn is_free(&self, row: u32, wanted: &Item) -> bool {
        self.on_rows().all(|item| item.row != row || item.id == wanted.id || !is_together(item, wanted))
    }

    /// Makes room for a new row here. Those from this one on go up.
    fn insert_row(&mut self, at: u32) {
        self.items
            .iter_mut()
            .filter(|item| item.track == Track::Layer && item.row >= at)
            .for_each(|item| item.row += 1);
    }

    /// Whether somebody wants to see and change what is put there by itself.
    fn is_open(&self, row: u32) -> bool {
        self.on_rows().all(|item| item.row != row || !item.locked && !item.hidden)
    }

    /// Puts an item right above a row: on the next one if it is free there, or on a new one between them.
    fn put_above(&mut self, place: usize, row: u32) {
        let next = row + 1;
        if next <= self.top_row() && !(self.is_free(next, &self.items[place]) && self.is_open(next)) {
            self.insert_row(next);
        }
        self.items[place].row = next;
    }

    fn put_below(&mut self, place: usize, row: u32) {
        if let Some(next) = row.checked_sub(1).filter(|next| *next > 0)
            && self.is_free(next, &self.items[place])
            && self.is_open(next)
        {
            self.items[place].row = next;
            return;
        }
        self.insert_row(row);
        self.items[place].row = row;
    }

    /// The rows of the other layers that are there at the same time.
    fn rows_with(&self, place: usize) -> Vec<u32> {
        let own = &self.items[place];
        self.on_rows().filter(|item| item.id != own.id && is_together(item, own)).map(|item| item.row).collect()
    }

    /// Finds a row for an item. `row`: the one that was asked for. `is_new`: a new one right above it. Without a wish it
    /// lies on top of everything that is there at that time.
    pub(crate) fn find_row(&mut self, place: usize, row: Option<u32>, is_new: bool) -> Result<(), Refused> {
        match row {
            Some(row) if is_new => {
                let row = row.min(self.top_row());
                self.insert_row(row + 1);
                self.items[place].row = row + 1;
            }
            Some(row) => {
                let row = row.clamp(1, self.top_row() + 1);
                let own = self.items[place].id.clone();
                if self.on_rows().any(|item| item.row == row && item.locked && item.id != own) {
                    return Err(Refused::Locked);
                }
                self.items[place].row = row;
            }
            None => {
                let under = self.rows_with(place).into_iter().max().unwrap_or(0);
                let top = self.top_row();
                let suits = |row: &u32| self.is_open(*row) && self.is_free(*row, &self.items[place]);
                self.items[place].row = (under + 1..=top).find(suits).unwrap_or(top + 1);
            }
        }
        Ok(())
    }

    /// Changes what lies on top of what.
    pub(crate) fn order(&mut self, ids: &[String], order: Order) -> Result<(), Refused> {
        let mut places = Vec::new();
        for id in ids {
            let place = self.position(id)?;
            if self.items[place].track != Track::Layer {
                return Err(Refused::NoLayer);
            }
            places.push(place);
        }
        // several keep their own order
        places.sort_by_key(|place| self.items[*place].row);
        if matches!(order, Order::Forward | Order::Back) {
            // the one ahead goes first, so that they do not pass each other
            places.reverse();
        }
        for place in places {
            let (own, others) = (self.items[place].row, self.rows_with(place));
            let above = others.iter().copied().filter(|row| *row > own);
            let below = others.iter().copied().filter(|row| *row < own);
            let (above, below) = match order {
                Order::Forward => (above.min(), None),
                Order::Front => (above.max(), None),
                Order::Backward => (None, below.max()),
                Order::Back => (None, below.min()),
            };
            if let Some(row) = above {
                self.put_above(place, row);
            } else if let Some(row) = below {
                self.put_below(place, row);
            }
        }
        Ok(())
    }

    /// Hides, silences or locks a track or a row of layers.
    pub(crate) fn change_row(&mut self, track: Track, row: u32, look: RowLook) {
        let there =
            self.items.iter_mut().filter(|item| item.track == track && (track != Track::Layer || item.row == row));
        for item in there {
            item.hidden = look.hidden.unwrap_or(item.hidden);
            item.silent = look.silent.unwrap_or(item.silent);
            item.locked = look.locked.unwrap_or(item.locked);
        }
    }

    /// Whether a track or a row of layers takes nothing new.
    pub(crate) fn is_track_locked(&self, track: Track) -> bool {
        self.items.iter().any(|item| item.track == track && item.locked)
    }

    /// Gives every layer a row where it is alone at its time, closes empty rows, and lets everything on a row be hidden,
    /// silent and locked together. `changed`: the items that were just changed. They make way for the others.
    pub(crate) fn settle(&mut self, changed: &[String]) {
        for place in 0..self.items.len() {
            let item = &self.items[place];
            if item.track != Track::Layer {
                self.items[place].row = 0;
            } else if item.row == 0 {
                let under = self.items[..place].iter().filter(|other| other.track == Track::Layer);
                let under = under.filter(|other| is_together(other, item)).map(|other| other.row).max().unwrap_or(0);
                let row = (under + 1..).find(|row| self.is_free(*row, item)).unwrap_or(1);
                self.items[place].row = row;
            }
        }
        let mut row = 1;
        while row <= self.top_row() {
            let mut there: Vec<usize> = (0..self.items.len())
                .filter(|place| self.items[*place].track == Track::Layer && self.items[*place].row == row)
                .collect();
            there.sort_by_key(|place| (changed.contains(&self.items[*place].id), self.items[*place].start));
            let (mut kept, mut out): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
            for place in there {
                let is_alone = kept.iter().all(|other| !is_together(&self.items[*other], &self.items[place]));
                if is_alone { &mut kept } else { &mut out }.push(place);
            }
            if !out.is_empty() {
                let next = row + 1;
                if out.iter().any(|place| !self.is_free(next, &self.items[*place])) {
                    self.insert_row(next);
                }
                out.iter().for_each(|place| self.items[*place].row = next);
            }
            row += 1;
        }
        let mut rows: Vec<u32> = self.on_rows().map(|item| item.row).collect();
        rows.sort_unstable();
        rows.dedup();
        for item in self.items.iter_mut().filter(|item| item.track == Track::Layer) {
            item.row = rows.iter().take_while(|row| **row <= item.row).count() as u32;
        }
        self.agree(changed);
    }

    /// What was put on a row becomes like the others there.
    fn agree(&mut self, changed: &[String]) {
        let mut said: Vec<(Track, u32, [bool; 3])> = Vec::new();
        for is_changed in [false, true] {
            for item in self.items.iter().filter(|item| changed.contains(&item.id) == is_changed) {
                if !said.iter().any(|(track, row, _)| (*track, *row) == (item.track, item.row)) {
                    said.push((item.track, item.row, [item.hidden, item.silent, item.locked]));
                }
            }
        }
        self.agree_on_sounds(changed);
        for item in &mut self.items {
            if let Some((.., state)) = said.iter().find(|(track, row, _)| (*track, *row) == (item.track, item.row)) {
                [item.hidden, item.silent, item.locked] = *state;
            }
        }
    }
}

impl Placed<'_> {
    /// Whether it lies over the main track.
    pub fn is_layer(&self) -> bool {
        self.item.track == Track::Layer
    }
}
