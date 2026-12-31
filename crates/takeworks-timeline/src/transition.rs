//! How one item of the main track goes over into the next one.
//!
//! It lies half before the cut and half after it, so nothing on the timeline moves when there is one. Both items are
//! seen for that time, the first one with pictures after its end and the second one with pictures before its start. When a
//! file has no more of them, its last or first picture stands still.

use serde::{Deserialize, Serialize};

use crate::{Item, Placed, Pose, Refused, Timeline, Track};

/// The shortest and the longest one, in pictures.
const LENGTHS: (u32, u32) = (6, 60);
/// About half a second.
const USUAL: u32 = 16;
/// How much larger a picture gets when it comes closer.
const CLOSER: f64 = 0.35;

/// What is seen between two items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Way {
    /// Nothing, one follows the other at once.
    Cut,
    /// The second one appears over the first one.
    Fade,
    /// The first one gets black, then the second one appears.
    Black,
    /// The second one pushes the first one out to the left.
    Slide,
    /// The first one comes closer while the second one appears.
    Zoom,
}

fn default_true() -> bool {
    true
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_true(value: &bool) -> bool {
    *value
}

/// How an item comes after the one before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    /// What is seen.
    pub way: Way,
    /// How many pictures it takes. When one of the items is too short for it, it is shorter.
    pub length: u32,
    /// Whether the sound of both sides blends over the transition. On by default, also for older videos.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub blend_sound: bool,
}

/// Two items that are seen together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Crossing<'a> {
    /// The one that goes.
    pub first: Placed<'a>,
    /// The one that comes.
    pub second: Placed<'a>,
    /// What is seen.
    pub way: Way,
    /// How many pictures of it are on each side of the cut.
    pub half: u32,
    /// Whether the sound blends over the crossing.
    pub blend_sound: bool,
}

impl Crossing<'_> {
    /// Its first picture in the video.
    pub fn start(&self) -> u32 {
        self.second.start - self.half
    }

    /// The picture after its last one.
    pub fn end(&self) -> u32 {
        self.second.start + self.half
    }

    /// Where the whole picture of each item is, for every picture of the transition. The second one lies over the
    /// first one. This is the only place that says how a transition looks.
    pub fn poses(&self) -> [Vec<Pose>; 2] {
        let count = 2 * self.half;
        let sides = (0..count).map(|i| self.way.sides(f64::from(i + 1) / f64::from(count + 1)));
        let (first, second) = sides.unzip();
        [first, second]
    }

    /// For how many pictures the first item stands still at its end and the second one at its start, because their
    /// files have no more.
    pub fn held(&self) -> (u32, u32) {
        if self.way == Way::Black {
            return (0, 0);
        }
        let ends = |part: &Placed| part.media.frames > 0;
        let after = |Placed { item, media, .. }: &Placed| item.frames_of(media).saturating_sub(item.from + item.length);
        let missing = |part: &Placed, there: u32| if ends(part) { self.half.saturating_sub(there) } else { 0 };
        (missing(&self.first, after(&self.first)), missing(&self.second, self.second.item.from))
    }
}

impl Way {
    /// Both sides when this part of the time is over.
    fn sides(self, part: f64) -> (Pose, Pose) {
        let still = Pose::STILL;
        // slow at both ends
        let eased = part * part * (3.0 - 2.0 * part);
        match self {
            Self::Cut => (still, still),
            Self::Fade => (still, Pose { opacity: part, ..still }),
            Self::Black => (
                Pose { opacity: (1.0 - 2.0 * part).max(0.0), ..still },
                Pose { opacity: (2.0 * part - 1.0).max(0.0), ..still },
            ),
            Self::Slide => (Pose { x: 0.5 - eased, ..still }, Pose { x: 1.5 - eased, ..still }),
            Self::Zoom => (
                Pose { scale: 1.0 + CLOSER * eased, ..still },
                Pose { scale: 1.0 + CLOSER * (1.0 - eased), opacity: eased, ..still },
            ),
        }
    }
}

impl Item {
    /// Only what follows another one on the main track can have a transition.
    pub(crate) fn tidy_transition(&mut self) {
        let is_kept = |transition: &Transition| self.track == Track::Main && transition.way != Way::Cut;
        self.transition = self.transition.filter(is_kept).map(|Transition { way, length, blend_sound }| Transition {
            way,
            // the same on both sides of the cut
            length: length.clamp(LENGTHS.0, LENGTHS.1) / 2 * 2,
            blend_sound,
        });
    }
}

impl Timeline {
    /// All transitions that are seen, in order.
    pub fn crossings(&self) -> Vec<Crossing<'_>> {
        let mut main = self.placed();
        main.retain(|part| part.item.track == Track::Main && !part.item.hidden);
        main.windows(2)
            .filter_map(|two| {
                let (first, second) = (two[0], two[1]);
                let Transition { way, length, blend_sound } = second.item.transition?;
                // an item can have one at each end, so each gets no more than half of it
                let half = (length / 2).min(first.item.length / 2).min(second.item.length / 2);
                (way != Way::Cut && half > 0).then_some(Crossing { first, second, way, half, blend_sound })
            })
            .collect()
    }

    /// Says how these items come after the ones before them.
    pub(crate) fn go_over(
        &mut self,
        ids: &[String],
        way: Option<Way>,
        length: Option<u32>,
        blend_sound: Option<bool>,
    ) -> Result<(), Refused> {
        for id in ids {
            let place = self.position(id)?;
            if self.items[place].track != Track::Main {
                return Err(Refused::NoCut);
            }
            if self.items.iter().position(|item| item.track == Track::Main) == Some(place) {
                return Err(Refused::NothingBefore);
            }
            let old = self.items[place].transition;
            let way = way.or(old.map(|old| old.way)).unwrap_or(Way::Fade);
            let length = length.or(old.map(|old| old.length)).unwrap_or(USUAL);
            let blend_sound = blend_sound.or(old.map(|old| old.blend_sound)).unwrap_or(true);
            self.items[place].transition = Some(Transition { way, length, blend_sound });
            self.keep_within(place)?;
        }
        Ok(())
    }
}
