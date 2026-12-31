//! Sentences that go on a little over the edge of a scene. On the page nobody notices, because the next scene follows.
//! When something else follows, the last bit of a word would be missing there, and be heard alone somewhere else.

use takeworks_timeline::{FPS, Placed};
use takeworks_video::Sentence;

/// The longest bit that stays with its sentence, in pictures. The interface uses the same number, in `page.ts`.
const SPILL: u32 = 8;

/// How many pictures the sound of an item starts and ends away from its picture. Below zero is earlier.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Shift {
    pub start: i32,
    pub end: i32,
}

/// First picture of each sentence on the page, and the one after its last.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a video is a few hours long at most")]
pub(super) fn ranges(sentences: &[Sentence]) -> Vec<(u32, u32)> {
    let picture = |second: f64| second.max(0.0) * f64::from(FPS);
    sentences.iter().map(|s| (picture(s.start).floor() as u32, picture(s.end).ceil() as u32)).collect()
}

/// Only edges as they were drawn are looked at. Where the user cut, the user decided.
pub(super) fn shift(part: &Placed, said: &[(u32, u32)], goes_on: bool, is_continued: bool) -> Shift {
    let (media, item) = (&part.media, &part.item);
    if !media.is_scene() {
        return Shift::default();
    }
    let at = |edge: u32| {
        let (first, last) = said.iter().find(|(first, last)| *first < edge && edge < *last)?;
        let (before, after) = (edge - first, last - edge);
        // the shorter side goes to where the longer one is
        #[expect(clippy::cast_possible_wrap, reason = "at most SPILL")]
        match after <= before {
            true if after <= SPILL => Some(after as i32),
            false if before <= SPILL => Some(-(before as i32)),
            _ => None,
        }
    };
    let is_whole_start = item.from == 0 && item.fade_in == 0 && !goes_on;
    let is_whole_end = item.from + item.length >= media.frames && item.fade_out == 0 && !is_continued;
    Shift {
        start: is_whole_start.then(|| at(media.first)).flatten().unwrap_or(0),
        end: is_whole_end.then(|| at(media.first + media.frames)).flatten().unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use takeworks_timeline::{Page, PageScene, Timeline};

    use super::*;

    /// Two scenes of 100 pictures, with something else between them when `is_apart`.
    fn shifts(said: (u32, u32), is_apart: bool) -> Vec<Shift> {
        let scene = |name: &str, first| PageScene { name: name.into(), first, frames: 100 };
        let mut timeline = Timeline::of_page(&Page { scenes: vec![scene("Ice", 0), scene("Glass", 100)], music: None });
        if is_apart {
            timeline.items.swap(0, 1);
        }
        let placed = timeline.placed();
        placed.iter().map(|part| shift(part, &[said], !is_apart, !is_apart)).collect()
    }

    #[test]
    fn the_bit_of_a_sentence_over_an_edge_stays_with_the_sentence() {
        let none = Shift::default();
        // Glass comes first now, so it starts after the end of the last word, and Ice says all of it
        assert_eq!(shifts((40, 104), true), [Shift { start: 4, end: 0 }, Shift { start: 0, end: 4 }]);
        // the other way round: the sentence of Glass starts a little early
        assert_eq!(shifts((97, 160), true), [Shift { start: -3, end: 0 }, Shift { start: 0, end: -3 }]);
        // half a sentence is no small bit, and scenes in their own order need nothing
        assert_eq!(shifts((40, 130), true), [none, none]);
        assert_eq!(shifts((40, 104), false), [none, none]);
        assert_eq!(shifts((40, 100), true), [none, none]);
    }
}
