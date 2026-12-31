//! How fast a clip or a sound is played.
//!
//! An item counts its pictures as they are played, so that cuts, keys and the sound mix stay exact at any speed. Which
//! picture of the file that is comes from [`Speed::file`] alone, for the preview, the finished file and the agent.

use std::ops::Range;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Item, Media, Placed, Refused, SHORTEST, Timeline, Track, limits::LONGEST_PHOTO};

/// How many times as fast as it was recorded, in steps of a hundredth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Speed(u32);

impl Default for Speed {
    fn default() -> Self {
        Self::USUAL
    }
}

impl Speed {
    /// As it was recorded.
    pub const USUAL: Self = Self(100);
    /// The slowest.
    pub const SLOWEST: Self = Self(25);
    /// The fastest.
    pub const FASTEST: Self = Self(400);

    /// The nearest speed there is.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is between the limits")]
    pub fn of(times: f64) -> Self {
        if !times.is_finite() {
            return Self::USUAL;
        }
        Self((times * 100.0).round().clamp(f64::from(Self::SLOWEST.0), f64::from(Self::FASTEST.0)) as u32)
    }

    /// In hundredths.
    pub fn percent(self) -> u32 {
        self.0
    }

    /// 1 is as it was recorded.
    pub fn times(self) -> f64 {
        f64::from(self.0) / 100.0
    }

    /// Whether it is as it was recorded.
    pub fn is_usual(&self) -> bool {
        *self == Self::USUAL
    }

    /// The picture of the file that is shown as this one.
    pub fn file(self, played: u32) -> u32 {
        whole(u64::from(played) * u64::from(self.0) / 100)
    }

    /// The first one played that shows this picture of the file, or a later one when it is skipped. Of the number of
    /// pictures in a file it is how many are played.
    pub fn played(self, file: u32) -> u32 {
        whole((u64::from(file) * 100).div_ceil(u64::from(self.0)))
    }

    /// A place counted at this speed, counted at another one.
    fn at(self, played: i64, new: Self) -> i64 {
        let (by, new) = (played * i64::from(self.0), i64::from(new.0));
        (2 * by + new).div_euclid(2 * new)
    }

    /// The same for a place that is not before the start.
    pub(crate) fn at_whole(self, played: u32, new: Self) -> u32 {
        u32::try_from(self.at(i64::from(played), new)).unwrap_or(u32::MAX)
    }
}

fn whole(number: u64) -> u32 {
    u32::try_from(number).unwrap_or(u32::MAX)
}

impl Serialize for Speed {
    fn serialize<S: Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_f64(self.times())
    }
}

impl<'de> Deserialize<'de> for Speed {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        f64::deserialize(from).map(Self::of)
    }
}

impl Item {
    /// How many pictures of its file can be played at its speed. 0 for what can stay as long as it has to.
    pub fn frames_of(&self, media: &Media) -> u32 {
        self.speed.played(media.frames)
    }

    /// `was` and `is`: the pictures that were used and are used now. A key at the last one is at the last one again.
    fn scale_keys(&mut self, (old, new): (Speed, Speed), was: Range<u32>, is: &Range<u32>) {
        let (first, last) = (i64::from(is.start), i64::from(is.end) - 1);
        for key in self.keys.values_mut().flatten() {
            let is_seen = (i64::from(was.start)..i64::from(was.end)).contains(&key.at);
            key.at = old.at(key.at, new);
            if is_seen {
                key.at = key.at.clamp(first, last.max(first));
            }
        }
    }

    /// Plays the same part of its file faster or slower.
    fn play_at(&mut self, new: Speed, media: &Media) {
        let (old, was) = (self.speed, self.from..self.from + self.length);
        // what goes to the end of the file still does, whatever is rounded
        let is_to_end = was.end >= old.played(media.frames);
        self.from = old.at_whole(self.from, new);
        let until = if is_to_end { new.played(media.frames) } else { old.at_whole(was.end, new) };
        self.length = until.saturating_sub(self.from).max(SHORTEST);
        self.speed = new;
        self.keep_within(media);
        self.scale_keys((old, new), was, &(self.from..self.from + self.length));
        self.tidy_keys();
    }
}

impl Placed<'_> {
    /// The picture of its file that is seen at one of its pictures, counted from its first one.
    pub fn picture(&self, at: u32) -> u32 {
        self.item.speed.file(self.item.from + at)
    }
}

impl Timeline {
    /// Plays clips and sounds at another speed. The words, photos and objects over a clip last as long as before,
    /// measured on the clip.
    pub(crate) fn play_at(&mut self, ids: &[String], new: Speed) -> Result<(), Refused> {
        for id in ids {
            let place = self.position(id)?;
            let item = &self.items[place];
            let media = self.file_of(item).ok_or(Refused::NoMedia)?.clone();
            if media.is_scene() {
                return Err(Refused::DrawnScene);
            }
            if item.track == Track::Captions || media.frames == 0 {
                return Err(Refused::NoSpeed);
            }
            let old = item.speed;
            if old == new {
                continue;
            }
            if item.track == Track::Main {
                self.stretch_over(id, ids, (old, new));
            }
            self.items[place].play_at(new, &media);
        }
        Ok(())
    }

    /// What lies only over this item of the main track and has no pictures of its own gets longer or shorter with it.
    /// Where it starts follows later, see `follow`.
    fn stretch_over(&mut self, id: &str, ids: &[String], (old, new): (Speed, Speed)) {
        let placed = self.placed();
        let Some(under) = placed.iter().find(|part| part.item.id == id) else { return };
        let is_over = |part: &&Placed| {
            part.item.track == Track::Layer
                && part.media.frames == 0
                && under.start <= part.start
                && part.end() <= under.end()
                && !ids.contains(&part.item.id)
        };
        let over: Vec<String> = placed.iter().filter(is_over).map(|part| part.item.id.clone()).collect();
        for item in self.items.iter_mut().filter(|item| over.contains(&item.id)) {
            let was = 0..item.length;
            item.length = old.at_whole(item.length, new).clamp(SHORTEST, LONGEST_PHOTO);
            item.scale_keys((old, new), was, &(0..item.length));
            item.tidy_keys();
        }
    }
}
