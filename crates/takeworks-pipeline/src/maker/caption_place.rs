//! Where captions go: low in the picture, above what the apps on a phone put there, and never over a face or over the
//! captions a page has already.

use std::collections::HashMap;

use takeworks_timeline::{FPS, Fit, Line, Text, Timeline, Track};
use takeworks_video::Frame;

/// From one line to the next, for letters of size 1.
const LINE: f64 = 1.24;
/// How wide a letter is on average, for letters of size 1.
const LETTER: f64 = 0.55;
/// How far the next place is, as a part of the height.
const STEP: f64 = 0.06;
/// Low places that are tried before one at the top.
const LOW: usize = 4;
/// A face is a bit larger than what is found of it.
const AROUND: f64 = 0.04;
/// How much of a caption may lie over something else. Low and at a chin is better than far away from it.
const TOUCH: f64 = 0.08;

/// What was found at one second of a file. `None`: the whole time.
#[derive(Debug, Clone)]
pub(super) struct Seen {
    pub second: Option<f64>,
    /// Left, top, width and height, in pixels of the file.
    pub faces: Vec<[f64; 4]>,
}

/// A box in the frame, from 0 to 1: left, top, right, bottom.
type Area = [f64; 4];

/// The part of a frame that stays free on a phone. The pages of the app keep to the same one.
#[derive(Debug, Clone, Copy)]
pub(super) struct Room {
    /// How wide captions get, as a part of the frame.
    pub width: f64,
    /// Where they end, counted from the lower side.
    bottom: f64,
    /// Where they may begin.
    top: f64,
    frame: Frame,
}

impl Room {
    pub(super) fn of(frame: Frame, is_safe_zone: bool) -> Self {
        let tall = f64::from(frame.height) / f64::from(frame.width);
        let (width, bottom, top) = if tall < 1.0 {
            (0.74, 0.066, 0.06)
        } else if tall <= 1.6 {
            (0.74, 0.1, 0.07)
        } else {
            // buttons at the right, and the name and the words of the post at the bottom
            (if is_safe_zone { 0.7 } else { 0.72 }, 0.24, 0.13)
        };
        Self { width, bottom, top, frame }
    }

    /// Pixels for a letter of size 1.
    fn unit(&self) -> f64 {
        f64::from(self.frame.width.min(self.frame.height)) / 1080.0
    }

    /// How many letters a caption has at most, so that it takes two lines, or one in a wide frame.
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a small number")]
    pub(super) fn letters(&self, text: &Text) -> usize {
        let line = self.width * f64::from(self.frame.width) / (text.size * LETTER * self.unit());
        (line * 1.7).clamp(16.0, 42.0) as usize
    }

    /// How high a caption may get, as a part of the frame.
    fn height(&self, text: &Text, at_once: u8) -> f64 {
        let is_wide = self.frame.width > self.frame.height;
        let lines = if matches!(at_once, 1 | 2) || is_wide { 1.0 } else { 2.0 };
        lines * LINE * text.size * self.unit() / f64::from(self.frame.height)
    }

    /// Places for the middle of a caption, the usual one first.
    pub(super) fn places(&self, text: &Text, at_once: u8) -> Vec<f64> {
        let half = self.height(text, at_once) / 2.0;
        let (low, high) = (1.0 - self.bottom - half, self.top + half);
        let steps = (0..).map(|i| low - STEP * f64::from(i)).take_while(|y| *y > high + STEP / 2.0);
        let mut places: Vec<f64> = steps.collect();
        places.insert(LOW.min(places.len()), high);
        places
    }
}

/// What captions should not cover.
pub(super) struct Obstacles<'a> {
    /// Faces in each file.
    pub seen: HashMap<String, Vec<Seen>>,
    pub frame: Frame,
    pub room: &'a Room,
    /// The seconds at which the page shows captions of its own.
    pub page: Vec<(f64, f64)>,
}

/// What lies behind a caption.
#[derive(Default)]
struct Behind {
    faces: Vec<Area>,
    /// Captions of the page.
    words: Vec<Area>,
}

impl Obstacles<'_> {
    /// The place for the captions of each file. All of a file have the same one, because a single line somewhere else
    /// looks like a mistake.
    pub(super) fn places(&self, timeline: &Timeline, lines: &[&Line]) -> HashMap<String, f64> {
        let mut files: HashMap<String, Vec<&Line>> = HashMap::new();
        for line in lines {
            files.entry(line.item.media.clone()).or_default().push(line);
        }
        files.into_iter().map(|(media, lines)| (media, self.place(timeline, &lines))).collect()
    }

    /// The lowest place that is free most of the time. A face or a hand that is there for a moment moves nothing.
    fn place(&self, timeline: &Timeline, lines: &[&Line]) -> f64 {
        let Some(first) = lines.first() else { return 0.5 };
        let text = first.item.text.clone().unwrap_or_default();
        let at_once = first.item.caption.as_ref().map_or(0, |caption| caption.at_once);
        let (places, height) = (self.room.places(&text, at_once), self.room.height(&text, at_once));
        let behind: Vec<Behind> = lines.iter().map(|line| self.behind(timeline, line)).collect();
        let is_free = |y: f64, areas: &[Area]| {
            let half = (text.width / 2.0, height / 2.0);
            let caption = [0.5 - half.0, y - half.1, 0.5 + half.0, y + half.1];
            areas.iter().all(|area| covered(&caption, area) <= TOUCH)
        };
        let on_faces = |y: f64| behind.iter().filter(|behind| !is_free(y, &behind.faces)).count();
        // words over words cannot be read, so not even one may lie there
        let on_words = |y: f64| behind.iter().filter(|behind| !is_free(y, &behind.words)).count();
        let suits = |y: &f64| on_words(*y) == 0 && on_faces(*y) * 2 <= lines.len();
        let fewest = || places.iter().copied().min_by_key(|y| (on_words(*y), on_faces(*y)));
        places.iter().copied().find(suits).or_else(fewest).unwrap_or(0.5)
    }

    /// What is in the picture while this caption is seen.
    fn behind(&self, timeline: &Timeline, line: &Line) -> Behind {
        let mut behind = Behind::default();
        let second = |picture: u32| f64::from(picture) / f64::from(FPS);
        for part in timeline.placed() {
            let (start, end) = (line.start.max(part.start), line.end.min(part.end()));
            if part.item.track != Track::Main || start >= end {
                continue;
            }
            let (from, to) = (part.picture(start - part.start), part.picture(end - part.start));
            if part.media.is_scene() {
                let (from, to) = (second(part.media.first + from), second(part.media.first + to));
                if self.page.iter().any(|(start, end)| *start < to && from < *end) {
                    // where the app asks a page to put them, two lines of them
                    let lower = 1.0 - self.room.bottom;
                    behind.words.push([0.0, lower - 0.1, 1.0, lower + 0.02]);
                }
                continue;
            }
            let (from, to) = (second(from) - 1.0, second(to) + 1.0);
            let seen = self.seen.get(&part.media.id).into_iter().flatten();
            let seen = seen.filter(|seen| seen.second.is_none_or(|second| (from..=to).contains(&second)));
            let size = (part.media.width, part.media.height);
            let faces = seen.flat_map(|seen| &seen.faces);
            behind.faces.extend(faces.map(|face| self.in_frame(*face, size, part.item.fit)));
        }
        behind
    }

    /// A box of a file where it is in the frame.
    fn in_frame(&self, [left, top, width, height]: [f64; 4], size: (u32, u32), fit: Fit) -> Area {
        let (wide, tall) = (f64::from(self.frame.width), f64::from(self.frame.height));
        let (own_wide, own_tall) = (f64::from(size.0.max(1)), f64::from(size.1.max(1)));
        let (a, b) = (wide / own_wide, tall / own_tall);
        let scale = if fit == Fit::Fill { a.max(b) } else { a.min(b) };
        let x = |x: f64| ((x - own_wide / 2.0) * scale + wide / 2.0) / wide;
        let y = |y: f64| ((y - own_tall / 2.0) * scale + tall / 2.0) / tall;
        let (more_x, more_y) = (width * AROUND, height * AROUND);
        [x(left - more_x), y(top - more_y), x(left + width + more_x), y(top + height + more_y)]
    }
}

/// How much of the first box lies under the second, from 0 to 1.
fn covered(first: &Area, second: &Area) -> f64 {
    let side = |low: usize, high: usize| (first[high].min(second[high]) - first[low].max(second[low])).max(0.0);
    side(0, 2) * side(1, 3) / ((first[2] - first[0]) * (first[3] - first[1])).max(1e-9)
}

#[cfg(test)]
mod tests {
    use takeworks_timeline::{CaptionLook, Command, Item, Kind, Media, Word};

    use super::*;

    /// Six sentences in a clip of 1080x1920.
    fn talk() -> Timeline {
        let mut timeline = Timeline::default();
        let kind = Kind::Video;
        let id = timeline.add_media(Media {
            clip: "a".into(),
            kind,
            frames: 300,
            width: 1080,
            height: 1920,
            ..Media::default()
        });
        let add = Command::Add { media: id.clone(), track: None, index: None, start: 0, row: None, new_row: false };
        timeline.apply(&[add], None).unwrap();
        let line = |start| {
            let words = [Word { text: "Ice".into(), start, end: start + 20 }];
            Item::of_words(&words, start + 30, &CaptionLook::Clean.text(""), CaptionLook::Clean.pace())
        };
        timeline.caption(&id, (0..6).map(|i| line(i * 50)).collect());
        timeline
    }

    /// Where its captions go, and the places there are.
    fn place(faces: Vec<Seen>) -> (f64, Vec<f64>) {
        let (timeline, frame) = (talk(), Frame::VERTICAL);
        let room = Room::of(frame, false);
        let seen = HashMap::from([("m1".into(), faces)]);
        let obstacles = Obstacles { seen, frame, room: &room, page: Vec::new() };
        let lines = timeline.captions();
        let found = obstacles.places(&timeline, &lines.iter().collect::<Vec<_>>());
        (found["m1"], room.places(&CaptionLook::Clean.text(""), 0))
    }

    #[test]
    fn captions_are_low_and_stay_off_faces() {
        let (found, usual) = place(Vec::new());
        assert!(found == usual[0] && (0.66..0.76).contains(&found), "{found}");

        // a face high up is in nobody's way
        let face = |second, top| Seen { second: Some(second), faces: vec![[300.0, top, 400.0, 400.0]] };
        let always = |top: f64| (0..10).map(|second| face(f64::from(second), top)).collect::<Vec<_>>();
        assert_eq!(place(always(300.0)).0, usual[0]);

        // one that is low the whole time moves them
        assert!(place(always(1150.0)).0 < 0.55);

        // one that is low for a moment moves none, not even the caption there
        assert_eq!(place(vec![face(0.0, 1150.0), face(5.0, 300.0)]).0, usual[0]);
    }

    #[test]
    fn a_wide_clip_is_cut_to_the_frame() {
        let (room, frame) = (Room::of(Frame::VERTICAL, false), Frame::VERTICAL);
        let obstacles = Obstacles { seen: HashMap::new(), frame, room: &room, page: Vec::new() };
        let middle = [960.0 - 50.0, 540.0 - 50.0, 100.0, 100.0];
        let [left, top, right, bottom] = obstacles.in_frame(middle, (1920, 1080), Fit::Fill);
        assert!((left + right - 1.0).abs() < 1e-9 && (top + bottom - 1.0).abs() < 1e-9);
        let small = obstacles.in_frame(middle, (1920, 1080), Fit::Fit);
        assert!(small[2] - small[0] < (right - left) / 2.0);
    }

    #[test]
    fn every_frame_keeps_captions_in_its_free_part() {
        for frame in Frame::ALL {
            let room = Room::of(frame, true);
            for look in CaptionLook::ALL {
                let (text, at_once) = (look.text(""), look.pace().0);
                let half = room.height(&text, at_once) / 2.0;
                for y in room.places(&text, at_once) {
                    assert!(
                        y - half >= room.top - 1e-9 && y + half <= 1.0 - room.bottom + 1e-9,
                        "{} {look:?}",
                        frame.code
                    );
                }
            }
        }
    }
}
