//! A zoom that follows the clicks in a recording of a screen. It is made of keys like any other movement, so a hand can
//! change them. As long as none did, they are made again whenever the clip is cut, mirrored, faster or in another frame.

use serde::{Deserialize, Serialize};

use crate::{
    Ease, FPS, Fit, Item, Key, Media, Property, Refused, Timeline, Track, Values,
    keys::{MOST_KEYS, PLACE},
};

/// The picture starts to come closer this many pictures before the first click of a place, and takes that many.
const BEFORE: u32 = 2 * FPS / 5;
const COMING: u32 = 3 * FPS / 5;
/// After the last click it stays this long, and then takes that long to go back.
const AFTER: u32 = 6 * FPS / 5;
const GOING: u32 = 4 * FPS / 5;
/// All of the screen is seen for at least this long. Otherwise the picture goes straight to the next place.
const REST: u32 = FPS;
/// Clicks near each other are one place when less than this lies between them, and all others below the second value.
const TOGETHER: u32 = 2 * FPS;
const AT_ONCE: u32 = FPS;
/// The part of what is seen in which the clicks of one place have to be.
const ROOM: f64 = 0.7;

/// The frame an item is made for when nobody said it.
const UPRIGHT: (u32, u32) = (1080, 1920);

/// A click in a recording.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "(u32, f64, f64)", into = "(u32, f64, f64)")]
pub struct Click {
    /// The picture of the file.
    pub at: u32,
    /// Where, from 0 at the left to 1 at the right.
    pub x: f64,
    /// The same from the top.
    pub y: f64,
}

impl From<(u32, f64, f64)> for Click {
    fn from((at, x, y): (u32, f64, f64)) -> Self {
        Self { at, x, y }
    }
}

impl From<Click> for (u32, f64, f64) {
    fn from(click: Click) -> Self {
        (click.at, click.x, click.y)
    }
}

/// How close the picture comes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Strength {
    /// A little.
    Weak,
    /// So that small words can be read.
    #[default]
    Medium,
    /// Only the place itself.
    Strong,
}

impl Strength {
    /// How many times larger than when all of the height or width is seen.
    fn times(self) -> f64 {
        match self {
            Self::Weak => 1.4,
            Self::Medium => 1.8,
            Self::Strong => 2.4,
        }
    }
}

/// What an item remembers of the zoom that follows its clicks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Follow {
    /// How close it comes.
    pub strength: Strength,
    /// How the item filled the frame before.
    pub fit: Fit,
    /// The frame it was made for.
    pub frame: (u32, u32),
    /// Whether a hand changed the points since. Then they stay as they are.
    #[serde(default, skip_serializing_if = "crate::is_not")]
    pub by_hand: bool,
}

/// Which part of the recording is seen: how large it is, and where its middle is in the frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// 1 is its own size.
    pub scale: f64,
    /// Its middle, from the left.
    pub x: f64,
    /// The same from the top.
    pub y: f64,
}

/// Clicks that are seen together.
struct Place {
    first: u32,
    last: u32,
    /// The least and the most of both directions.
    x: (f64, f64),
    y: (f64, f64),
}

impl Place {
    fn with(&self, click: &Click) -> Self {
        let wider = |(least, most): (f64, f64), value: f64| (least.min(value), most.max(value));
        Self { first: self.first, last: click.at, x: wider(self.x, click.x), y: wider(self.y, click.y) }
    }

    /// The largest scale at which all of its clicks are well within the frame.
    fn largest(&self, size: (f64, f64)) -> f64 {
        let side = |(least, most): (f64, f64), size: f64| ROOM / (size * (most - least)).max(1e-9);
        side(self.x, size.0).min(side(self.y, size.1))
    }

    fn view(&self, size: (f64, f64), scale: f64) -> View {
        let middle = |(least, most): (f64, f64), size: f64| 0.5 - (f64::midpoint(least, most) - 0.5) * size * scale;
        View { scale, x: middle(self.x, size.0), y: middle(self.y, size.1) }.within(size)
    }
}

impl View {
    /// Moved so that no edge of the recording is seen.
    fn within(self, size: (f64, f64)) -> Self {
        let side = |place: f64, size: f64| {
            let free = ((size * self.scale - 1.0) / 2.0).max(0.0);
            place.clamp(0.5 - free, 0.5 + free)
        };
        Self { x: side(self.x, size.0), y: side(self.y, size.1), ..self }
    }
}

/// The scale at which a picture of this size, in parts of the frame, just covers all of it.
fn covering(size: (f64, f64)) -> f64 {
    (1.0 / size.0).max(1.0 / size.1)
}

/// What is seen of a recording, at the pictures where that begins or ends to change. Between them it goes smoothly.
///
/// `clicks`: in order. `length`: pictures of the recording. `size`: how large it is at scale 1, in parts of the frame.
/// The first view is there from the start. Without a click it is the only one.
pub fn follow_clicks(clicks: &[Click], length: u32, size: (f64, f64), strength: Strength) -> (View, Vec<(i64, View)>) {
    let whole = View { scale: covering(size), x: 0.5, y: 0.5 };
    let (mut together, mut at_once) = (TOGETHER, AT_ONCE);
    loop {
        let points = views(
            &places(clicks, (together, at_once), size, whole.scale * strength.times()),
            length,
            size,
            (whole, strength),
        );
        // a very long recording gets fewer places, each with more clicks
        if points.len() <= MOST_KEYS {
            return (whole, points);
        }
        (together, at_once) = (together * 3 / 2, at_once * 3 / 2);
    }
}

fn places(clicks: &[Click], (together, at_once): (u32, u32), size: (f64, f64), scale: f64) -> Vec<Place> {
    let mut places: Vec<Place> = Vec::new();
    for click in clicks {
        if let Some(place) = places.last_mut() {
            let (joined, apart) = (place.with(click), click.at.saturating_sub(place.last));
            if apart < at_once || apart < together && scale <= joined.largest(size) {
                *place = joined;
                continue;
            }
        }
        places.push(Place { first: click.at, last: click.at, x: (click.x, click.x), y: (click.y, click.y) });
    }
    places
}

fn views(places: &[Place], length: u32, size: (f64, f64), (whole, strength): (View, Strength)) -> Vec<(i64, View)> {
    let start = |place: &Place| i64::from(place.first) - i64::from(BEFORE);
    let mut points = Vec::new();
    // what is seen when the next place comes
    let mut now = whole;
    for (i, place) in places.iter().enumerate() {
        let scale = (whole.scale * strength.times()).min(place.largest(size)).max(whole.scale);
        points.push((start(place), now));
        now = place.view(size, scale);
        points.push((start(place) + i64::from(COMING), now));
        let leaves = i64::from(place.last + AFTER);
        let is_back = leaves + i64::from(GOING);
        let goes_back = match places.get(i + 1) {
            Some(next) => is_back + i64::from(REST) <= start(next),
            // half a way back at the end would look like a mistake
            None => is_back < i64::from(length),
        };
        if goes_back {
            points.extend([(leaves, now), (is_back, whole)]);
            now = whole;
        }
    }
    points
}

impl Media {
    /// How large it is in this frame when all of it is seen, in parts of the frame. The picture is drawn with even sides.
    fn size_in(&self, item: &Item, (wide, tall): (u32, u32)) -> (f64, f64) {
        let (width, height) = (
            f64::from(self.width) * (1.0 - item.crop.left - item.crop.right),
            f64::from(self.height) * (1.0 - item.crop.top - item.crop.bottom),
        );
        let (wide, tall) = (f64::from(wide.max(2)), f64::from(tall.max(2)));
        if width < 1.0 || height < 1.0 {
            return (1.0, 1.0);
        }
        let by = (wide / width).min(tall / height);
        let part = |side: f64, frame: f64| ((side * by / 2.0).round().max(1.0) * 2.0).min(frame) / frame;
        (part(width, wide), part(height, tall))
    }
}

impl Item {
    /// The clicks that are seen in it, counted like its keys and placed in what is left of the picture.
    fn clicks(&self, media: &Media) -> Vec<Click> {
        let part = |value: f64, (first, last): (f64, f64), is_turned: bool| {
            let value = (value - first) / (1.0 - first - last);
            if is_turned { 1.0 - value } else { value }
        };
        let crop = self.crop;
        let clicks = media.clicks.iter().map(|click| Click {
            at: self.speed.played(click.at),
            x: part(click.x, (crop.left, crop.right), self.mirror_x),
            y: part(click.y, (crop.top, crop.bottom), self.mirror_y),
        });
        let is_seen = |click: &Click| (0.0..=1.0).contains(&click.x) && (0.0..=1.0).contains(&click.y);
        clicks.filter(is_seen).collect()
    }

    /// Whether a hand gave it a place, a size or points for them.
    fn is_placed_by_hand(&self) -> bool {
        let usual = Self::default();
        match self.follows {
            Some(follow) => follow.by_hand,
            None => {
                (self.x, self.y, self.scale) != (usual.x, usual.y, usual.scale)
                    || PLACE.iter().any(|property| self.keys.contains_key(property))
            }
        }
    }

    /// Makes its points for the clicks of its file.
    fn follow(&mut self, media: &Media, follow: Follow) {
        let size = media.size_in(self, follow.frame);
        let (whole, points) = follow_clicks(&self.clicks(media), self.frames_of(media), size, follow.strength);
        self.follows = Some(follow);
        // the sides of a recording that does not have the shape of the frame can only be reached when all of it is there
        self.fit = if size == (1.0, 1.0) { follow.fit } else { Fit::Fit };
        self.hold(&Values { x: Some(whole.x), y: Some(whole.y), scale: Some(whole.scale), ..Values::default() });
        if points.is_empty() {
            return;
        }
        let of: [fn(&View) -> f64; 3] = [|view| view.x, |view| view.y, |view| view.scale];
        for (property, value) in PLACE.into_iter().zip(of) {
            let key = |(at, view): &(i64, View)| Key { at: *at, value: value(view), ease: Ease::Smooth };
            self.keys.insert(property, points.iter().map(key).collect());
        }
    }

    /// Its place and size are as they were before it followed anything.
    pub(crate) fn unfollow(&mut self) {
        let Some(follow) = self.follows.take() else { return };
        let usual = Self::default();
        self.hold(&Values { x: Some(usual.x), y: Some(usual.y), scale: Some(usual.scale), ..Values::default() });
        self.fit = follow.fit;
    }

    /// A hand changed its place or size. When nothing of the points is left, it just has another place.
    pub(crate) fn is_changed_by_hand(&mut self) {
        let Some(follow) = &mut self.follows else { return };
        follow.by_hand = true;
        if PLACE.iter().any(|property| self.keys.contains_key(property)) {
            return;
        }
        let usual = Self::default();
        if (self.x, self.y, self.scale) == (usual.x, usual.y, usual.scale) {
            self.fit = follow.fit;
        }
        self.follows = None;
    }

    /// Shows the same places of the recording in another frame, as closely as before.
    fn move_to_frame(&mut self, media: &Media, frame: (u32, u32)) {
        let Some(follow) = self.follows else { return };
        let (old, new) = (media.size_in(self, follow.frame), media.size_in(self, frame));
        let by = covering(new) / covering(old);
        let before = self.clone();
        let place = |property: Property, value: f64, at: i64| {
            let scale = before.value(Property::Scale, at);
            let (old, new) = if property == Property::X { (old.0, new.0) } else { (old.1, new.1) };
            let moved = 0.5 + (value - 0.5) * (new * by / old);
            let free = ((new * scale * by - 1.0) / 2.0).max(0.0);
            moved.clamp(0.5 - free, 0.5 + free)
        };
        for property in PLACE {
            for key in self.keys.get_mut(&property).into_iter().flatten() {
                key.value =
                    if property == Property::Scale { key.value * by } else { place(property, key.value, key.at) };
            }
        }
        let first = i64::from(self.from);
        (self.x, self.y) = (place(Property::X, self.x, first), place(Property::Y, self.y, first));
        self.scale *= by;
        self.follows = Some(Follow { frame, ..follow });
        self.fit = if new == (1.0, 1.0) { follow.fit } else { Fit::Fit };
        self.tidy_keys();
    }
}

impl Timeline {
    /// Lets recordings follow their clicks, or not any more. `replace`: also where a hand changed something.
    pub(crate) fn follow_clicks(
        &mut self,
        ids: &[String],
        strength: Option<Strength>,
        frame: Option<(u32, u32)>,
        replace: bool,
    ) -> Result<(), Refused> {
        for id in ids {
            let place = self.position(id)?;
            let media = self.file_of(&self.items[place]).ok_or(Refused::NoMedia)?.clone();
            let item = &mut self.items[place];
            if item.track != Track::Main || media.clicks.is_empty() {
                return Err(Refused::NoClicks);
            }
            let old = item.follows;
            if strength.is_none() && old.is_none() {
                continue;
            }
            if item.is_placed_by_hand() && !replace {
                return Err(Refused::PlacedByHand);
            }
            let Some(strength) = strength else {
                item.unfollow();
                continue;
            };
            let frame = frame.or(old.map(|old| old.frame)).unwrap_or(UPRIGHT);
            let fit = old.map_or(item.fit, |old| old.fit);
            item.follow(&media, Follow { strength, fit, frame, by_hand: false });
        }
        Ok(())
    }

    /// Makes the points again of everything whose points no hand changed.
    pub(crate) fn follow_again(&mut self) {
        for place in 0..self.items.len() {
            let Some(follow) = self.items[place].follows.filter(|follow| !follow.by_hand) else { continue };
            let Some(media) = self.file_of(&self.items[place]).cloned() else { continue };
            self.items[place].follow(&media, follow);
        }
    }

    /// The video has this frame now. What follows clicks shows the same places in it.
    pub fn use_frame(&mut self, frame: (u32, u32)) {
        for place in 0..self.items.len() {
            let Some(follow) = self.items[place].follows.filter(|follow| follow.frame != frame) else { continue };
            let Some(media) = self.file_of(&self.items[place]).cloned() else { continue };
            if follow.by_hand {
                self.items[place].move_to_frame(&media, frame);
            } else {
                self.items[place].follow(&media, Follow { frame, ..follow });
            }
        }
    }
}
