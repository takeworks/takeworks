//! Effects and layers belong to what is seen, so they move with it.

use crate::{Item, Speed, Timeline, Track};

/// An item of the main track and where it was.
#[derive(Debug, Clone)]
struct Place {
    id: String,
    start: u32,
    from: u32,
    length: u32,
    speed: Speed,
}

/// The main track before a change.
#[derive(Debug, Clone)]
pub(crate) struct Places(Vec<Place>);

impl Places {
    pub(crate) fn of(timeline: &Timeline) -> Self {
        let mut at = 0;
        let main = timeline.items.iter().filter(|item| item.track == Track::Main).map(|item| {
            let start = at;
            at += item.length;
            Place { id: item.id.clone(), start, from: item.from, length: item.length, speed: item.speed }
        });
        Self(main.collect())
    }

    fn end(&self) -> u32 {
        self.0.last().map_or(0, |place| place.start + place.length)
    }

    fn find(&self, id: &str) -> Option<&Place> {
        self.0.iter().find(|place| place.id == id)
    }

    /// Where something that began at `second` in the old order is now.
    fn moved(&self, at: u32, now: &Self) -> u32 {
        let Some(i) = self.0.iter().position(|place| at < place.start + place.length) else {
            // after the last picture: it keeps its distance from the end
            return now.end() + (at - self.end());
        };
        let old = &self.0[i];
        if let Some(new) = now.find(&old.id) {
            let picture = old.speed.at_whole(old.from + (at - old.start), new.speed);
            return new.start + picture.saturating_sub(new.from).min(new.length - 1);
        }
        // its picture is gone: it starts with what comes next
        self.0[i..].iter().find_map(|place| now.find(&place.id)).map_or(now.end(), |place| place.start)
    }
}

/// Moves the effects and the layers after the main track changed. `changed`: one that was put somewhere just now is left
/// alone.
pub(crate) fn follow(timeline: &mut Timeline, before: &Places, changed: &[String]) {
    let now = Places::of(timeline);
    let is_same =
        before.0.len() == now.0.len()
            && before.0.iter().zip(&now.0).all(|(a, b)| {
                (&a.id, a.start, a.from, a.length, a.speed) == (&b.id, b.start, b.from, b.length, b.speed)
            });
    if is_same || before.0.is_empty() {
        return;
    }
    let moves = |item: &&mut Item| matches!(item.track, Track::Effects | Track::Layer) && !changed.contains(&item.id);
    for item in timeline.items.iter_mut().filter(moves) {
        item.start = before.moved(item.start, &now);
    }
}
