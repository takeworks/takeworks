//! What an item can be, whatever was asked for.

use crate::{FPS, Item, Kind, MIDDLE, Media, Speed, Timeline, Track};

/// The shortest item, in pictures.
pub const SHORTEST: u32 = 3;
/// The longest file, in seconds.
pub const LONGEST_FILE: f64 = 1800.0;
/// The longest a photo may stay, in pictures.
pub(crate) const LONGEST_PHOTO: u32 = 600 * FPS;
/// The longest video, and where the last sound may start, in pictures. More sound does not fit in one WAV file.
pub(crate) const LATEST: u32 = 4 * 3600 * FPS;
const LOUDEST: f64 = 2.0;

impl Item {
    /// Puts everything within what the file has.
    pub(crate) fn keep_within(&mut self, media: &Media) {
        if media.frames == 0 {
            self.from = 0;
            self.length = self.length.clamp(SHORTEST, LONGEST_PHOTO);
        } else if media.kind == Kind::Scene {
            self.from = self.from.min(media.frames - 1);
            self.length = self.length.clamp(SHORTEST, LONGEST_PHOTO);
        } else {
            let frames = self.frames_of(media);
            let shortest = SHORTEST.min(frames);
            self.from = self.from.min(frames - shortest);
            self.length = self.length.clamp(shortest, frames - self.from);
        }
        if media.frames == 0 || media.is_scene() || self.track == Track::Captions {
            self.speed = Speed::USUAL;
        }
        self.start = if matches!(self.track, Track::Main | Track::Captions) { 0 } else { self.start.min(LATEST) };
        self.volume = if self.volume.is_finite() { self.volume.clamp(0.0, LOUDEST) } else { 1.0 };
        self.fade_in = self.fade_in.min(self.length);
        self.fade_out = self.fade_out.min(self.length - self.fade_in);
        // the middle never leaves the frame, so that a hand can always reach it
        let within = |place: f64| if place.is_finite() { place.clamp(0.0, 1.0) } else { MIDDLE };
        (self.x, self.y) = (within(self.x), within(self.y));
        self.tidy_picture(media);
        self.tidy_transition();
        self.tidy_words();
        self.tidy_keys();
    }
}

impl Timeline {
    /// The copy of a file turned out to have this many pictures. Items that used more are made shorter.
    pub fn measured(&mut self, id: &str, frames: u32) {
        let Some(media) = self.media.iter_mut().find(|media| media.id == id) else { return };
        media.frames = frames;
        let media = media.clone();
        let mut is_changed = false;
        for item in self.items.iter_mut().filter(|item| item.media == id) {
            let old = item.clone();
            item.keep_within(&media);
            is_changed |= *item != old;
        }
        self.revision += u64::from(is_changed);
    }
}
