//! Movement: values of an item that change while it is seen or heard.
//!
//! A key says what a property is at one picture. Between two keys the value goes from one to the other. What an item is
//! at a picture comes from [`Item::pose`] and [`Item::loudness`] alone, for the preview, the finished file and the agent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{FPS, Item, Media, Placed, Refused, Timeline, Track, Writing, text::NO_FILE};

/// The most keys of one property.
pub(crate) const MOST_KEYS: usize = 300;
/// What says which part of a picture is seen.
pub(crate) const PLACE: [Property; 3] = [Property::X, Property::Y, Property::Scale];
/// How much larger a slow zoom makes a picture.
const ZOOM: f64 = 1.15;
/// How far text goes in a slow pan, as a part of the frame.
const DRIFT: f64 = 0.05;
/// How long something takes to come or to go, in pictures.
const FADE: u32 = FPS / 2;
/// How long it takes to pop in: until it is a bit too large, and until it is itself.
const POP: (u32, u32) = (7, 11);

/// What can change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Property {
    /// Where the middle is, from the left.
    X,
    /// The same from the top.
    Y,
    /// 1 is its own size.
    Scale,
    /// Degrees, clockwise.
    Rotation,
    /// From 0, not seen, to 1.
    Opacity,
    /// 1 is as loud as the file.
    Volume,
}

/// How a value goes to the next key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ease {
    /// Always as fast.
    Linear,
    /// It starts and ends slowly.
    #[default]
    Smooth,
    /// It starts slowly.
    In,
    /// It ends slowly.
    Out,
    /// It stays, and jumps at the next key.
    Hold,
}

impl Ease {
    /// How much of the way is done, when this much of the time is over.
    fn at(self, time: f64) -> f64 {
        match self {
            Self::Linear => time,
            Self::Smooth => time * time * (3.0 - 2.0 * time),
            Self::In => time * time,
            Self::Out => time * (2.0 - time),
            Self::Hold => 0.0,
        }
    }
}

/// A value at one picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Counted in the file at the speed of the item, so a cut does not move it against the picture. For a photo and for text, which have no
    /// pictures of their own: from the first one of the item. It may lie outside of what is used.
    pub at: i64,
    /// The value.
    pub value: f64,
    /// How it goes on from here.
    #[serde(default)]
    pub ease: Ease,
}

/// The keys of an item, those of each property in order.
pub type Keys = BTreeMap<Property, Vec<Key>>;

/// Where something is and how it is seen.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Pose {
    /// Its middle in the frame, from 0 to 1.
    pub x: f64,
    /// The same from the top.
    pub y: f64,
    /// 1 is its own size.
    pub scale: f64,
    /// Degrees, clockwise.
    pub rotation: f64,
    /// From 0 to 1.
    pub opacity: f64,
}

/// Values for some properties. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Values {
    /// See [`Property::X`].
    pub x: Option<f64>,
    /// See [`Property::Y`].
    pub y: Option<f64>,
    /// See [`Property::Scale`].
    pub scale: Option<f64>,
    /// See [`Property::Rotation`].
    pub rotation: Option<f64>,
    /// See [`Property::Opacity`].
    pub opacity: Option<f64>,
    /// See [`Property::Volume`].
    pub volume: Option<f64>,
}

impl Values {
    fn each(&self) -> impl Iterator<Item = (Property, f64)> {
        let all = [
            (Property::X, self.x),
            (Property::Y, self.y),
            (Property::Scale, self.scale),
            (Property::Rotation, self.rotation),
            (Property::Opacity, self.opacity),
            (Property::Volume, self.volume),
        ];
        all.into_iter().filter_map(|(property, value)| Some((property, value?)))
    }
}

/// Movement that is made with one click. What it leaves are keys like all others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    /// Slowly closer, for as long as it is seen.
    ZoomIn,
    /// Slowly further away.
    ZoomOut,
    /// The view goes slowly to the left.
    PanLeft,
    /// The view goes slowly to the right.
    PanRight,
    /// It comes quickly and is a bit too large for a moment.
    PopIn,
    /// It appears.
    FadeIn,
    /// It disappears.
    FadeOut,
}

impl Pose {
    /// Just in the middle of the frame.
    pub const STILL: Self = Self { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 };
}

impl Property {
    /// The least and the most it can be.
    fn limits(self) -> (f64, f64) {
        match self {
            // it may come from outside, and the middle of something large is far outside when its edge is seen
            Self::X | Self::Y => (-5.0, 6.0),
            Self::Scale => (0.05, 10.0),
            Self::Rotation => (-3600.0, 3600.0),
            Self::Opacity => (0.0, 1.0),
            Self::Volume => (0.0, 2.0),
        }
    }

    /// How far off a value may be so that nobody sees or hears it.
    fn fineness(self) -> f64 {
        match self {
            Self::X | Self::Y | Self::Scale => 0.0002,
            Self::Rotation => 0.02,
            Self::Opacity | Self::Volume => 0.002,
        }
    }

    fn within(self, value: f64) -> Option<f64> {
        let (least, most) = self.limits();
        value.is_finite().then(|| value.clamp(least, most))
    }
}

/// The value between keys, which are in order. Before the first and after the last one it stays.
fn between(keys: &[Key], at: i64) -> Option<f64> {
    let next = keys.partition_point(|key| key.at <= at);
    let Some(from) = next.checked_sub(1).map(|i| keys[i]) else { return keys.first().map(|key| key.value) };
    let Some(to) = keys.get(next) else { return Some(from.value) };
    #[expect(clippy::cast_precision_loss, reason = "a video is not that long")]
    let time = (at - from.at) as f64 / (to.at - from.at) as f64;
    Some(from.value + (to.value - from.value) * from.ease.at(time))
}

/// Whether this can change over time for an item.
fn can_change(item: &Item, property: Property) -> bool {
    match item.track {
        Track::Main => true,
        // a text and an object have nothing to hear
        Track::Layer => property != Property::Volume || !item.media.is_empty(),
        Track::Music | Track::Effects => property == Property::Volume,
        Track::Captions => false,
    }
}

impl Item {
    /// Its first picture in the count of the keys.
    fn first(&self, has_pictures: bool) -> i64 {
        if has_pictures { i64::from(self.from) } else { 0 }
    }

    fn still(&self, property: Property) -> f64 {
        match property {
            Property::X => self.x,
            Property::Y => self.y,
            Property::Scale => self.scale,
            Property::Rotation => self.rotation,
            Property::Opacity => self.opacity,
            Property::Volume => self.volume,
        }
    }

    fn still_mut(&mut self, property: Property) -> &mut f64 {
        match property {
            Property::X => &mut self.x,
            Property::Y => &mut self.y,
            Property::Scale => &mut self.scale,
            Property::Rotation => &mut self.rotation,
            Property::Opacity => &mut self.opacity,
            Property::Volume => &mut self.volume,
        }
    }

    pub(crate) fn value(&self, property: Property, at: i64) -> f64 {
        self.keys.get(&property).and_then(|keys| between(keys, at)).unwrap_or_else(|| self.still(property))
    }

    /// Where it is and how it is seen at one of its pictures, counted from its first one. `media`: its file.
    pub fn pose(&self, media: &Media, picture: u32) -> Pose {
        let at = self.first(media.frames > 0) + i64::from(picture);
        let value = |property| self.value(property, at);
        Pose {
            x: value(Property::X),
            y: value(Property::Y),
            scale: value(Property::Scale),
            rotation: value(Property::Rotation),
            opacity: value(Property::Opacity),
        }
    }

    /// How loud it is there, without its fades.
    pub fn loudness(&self, media: &Media, picture: u32) -> f64 {
        self.value(Property::Volume, self.first(media.frames > 0) + i64::from(picture))
    }

    /// Whether it is seen in another way at different times.
    pub fn is_moving(&self) -> bool {
        self.keys.keys().any(|property| *property != Property::Volume)
    }

    /// Whether it is just put into the frame, without anything a hand changed.
    pub fn is_plain(&self) -> bool {
        !self.is_moving() && self.scale == 1.0 && self.rotation == 0.0 && self.opacity == 1.0
    }

    /// Points between which every changing value goes straight, so that a window can show what the finished file has
    /// without knowing how anything eases. They are counted like the keys.
    pub fn paths(&self) -> BTreeMap<Property, Vec<(i64, f64)>> {
        let path = |(property, keys): (&Property, &Vec<Key>)| (*property, path(keys, property.fineness()));
        self.keys.iter().map(path).collect()
    }

    /// Whether its loudness changes.
    pub fn is_swelling(&self) -> bool {
        self.keys.contains_key(&Property::Volume)
    }

    /// The pictures at which it has keys, counted from its first one, with how it goes on from there. Those that a cut
    /// hides are left out.
    pub fn keyed(&self, media: &Media) -> Vec<(u32, Ease, Vec<Property>)> {
        let first = self.first(media.frames > 0);
        let mut all: BTreeMap<u32, (Ease, Vec<Property>)> = BTreeMap::new();
        for (property, keys) in &self.keys {
            for key in keys {
                let Some(at) = u32::try_from(key.at - first).ok().filter(|at| *at < self.length) else { continue };
                all.entry(at).or_insert((key.ease, Vec::new())).1.push(*property);
            }
        }
        all.into_iter().map(|(at, (ease, properties))| (at, ease, properties)).collect()
    }

    /// Puts all keys and values in order and within what they can be.
    pub(crate) fn tidy_keys(&mut self) {
        self.scale = Property::Scale.within(self.scale).unwrap_or(1.0);
        self.rotation = Property::Rotation.within(self.rotation).unwrap_or(0.0);
        self.opacity = Property::Opacity.within(self.opacity).unwrap_or(1.0);
        if self.keys.is_empty() {
            return;
        }
        let mut keys = std::mem::take(&mut self.keys);
        keys.retain(|property, keys| {
            keys.retain_mut(|key| property.within(key.value).map(|value| key.value = value).is_some());
            keys.sort_by_key(|key| key.at);
            keys.dedup_by_key(|key| key.at);
            keys.truncate(MOST_KEYS);
            !keys.is_empty() && can_change(self, *property)
        });
        self.keys = keys;
    }

    /// The count of the keys begins this many pictures later.
    pub(crate) fn shift_keys(&mut self, by: i64) {
        self.keys.values_mut().flatten().for_each(|key| key.at -= by);
    }

    /// Something is the same all the time now.
    pub(crate) fn hold(&mut self, values: &Values) {
        for (property, value) in values.each() {
            if !can_change(self, property) {
                continue;
            }
            self.keys.remove(&property);
            *self.still_mut(property) = value;
        }
    }

    fn put_key(&mut self, property: Property, key: Key) {
        let keys = self.keys.entry(property).or_default();
        match keys.binary_search_by_key(&key.at, |key| key.at) {
            Ok(i) => keys[i] = key,
            Err(i) => keys.insert(i, key),
        }
    }

    /// Puts these keys in place of what is between the first and the last of them.
    fn put_stretch(&mut self, property: Property, stretch: &[Key]) {
        let (Some(first), Some(last)) = (stretch.first(), stretch.last()) else { return };
        let keys = self.keys.entry(property).or_default();
        keys.retain(|key| key.at < first.at || last.at < key.at);
        stretch.iter().for_each(|key| self.put_key(property, *key));
    }

    fn animate(&mut self, motion: Motion, has_pictures: bool) {
        let (first, long) = (self.first(has_pictures), i64::from(self.length));
        let last = first + long - 1;
        let key = |at: i64, value: f64, ease| Key { at: at.min(last), value, ease };
        // what is slow lasts as long as the item, however it moved before
        let mut slowly = |property, from: f64, to: f64| {
            self.keys.insert(property, vec![key(first, from, Ease::Linear), key(last, to, Ease::Linear)]);
        };
        // the edges of a layer are seen, so it only drifts
        let is_layer = self.track == Track::Layer;
        let (x, scale) = (self.x, self.scale);
        // a pan shows the picture a bit closer, so that there is something at both sides
        let side = if is_layer { DRIFT } else { (ZOOM - 1.0) / 2.0 };
        match motion {
            Motion::ZoomIn => slowly(Property::Scale, scale, scale * ZOOM),
            Motion::ZoomOut => slowly(Property::Scale, scale * ZOOM, scale),
            Motion::PanLeft | Motion::PanRight => {
                let side = if motion == Motion::PanLeft { side } else { -side };
                slowly(Property::X, x - side, x + side);
                if is_layer {
                    self.keys.remove(&Property::Scale);
                } else {
                    self.keys.insert(Property::Scale, vec![key(first, scale * ZOOM, Ease::Linear)]);
                }
            }
            Motion::PopIn => {
                let (large, done) = (first + i64::from(POP.0), first + i64::from(POP.1));
                let (over, after) =
                    (self.value(Property::Scale, large.min(last)), self.value(Property::Scale, done.min(last)));
                let pop = [
                    key(first, over * 0.6, Ease::Out),
                    key(large, over * 1.06, Ease::Smooth),
                    key(done, after, Ease::Linear),
                ];
                self.put_stretch(Property::Scale, &pop);
                let seen = self.value(Property::Opacity, large.min(last));
                self.put_stretch(Property::Opacity, &[key(first, 0.0, Ease::Out), key(first + 4, seen, Ease::Linear)]);
            }
            Motion::FadeIn => {
                let done = first + i64::from(FADE.min(self.length / 2).max(1));
                let seen = self.value(Property::Opacity, done);
                self.put_stretch(Property::Opacity, &[key(first, 0.0, Ease::Linear), key(done, seen, Ease::Linear)]);
            }
            Motion::FadeOut => {
                let begins = last - i64::from(FADE.min(self.length / 2).max(1));
                let seen = self.value(Property::Opacity, begins);
                self.put_stretch(Property::Opacity, &[key(begins, seen, Ease::Linear), key(last, 0.0, Ease::Linear)]);
            }
        }
    }
}

/// See [`Item::paths`].
fn path(keys: &[Key], fineness: f64) -> Vec<(i64, f64)> {
    let mut points = Vec::new();
    for pair in keys.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let long = to.at - from.at;
        let step = match from.ease {
            Ease::Linear => long,
            // it is still there at the last picture before the next key
            Ease::Hold => (long - 1).max(1),
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_precision_loss,
                reason = "a video is not that long"
            )]
            Ease::Smooth | Ease::In | Ease::Out => {
                // a curve that bends no more than 6 times its way leaves the line by an eighth of that
                let part = (8.0 * fineness / (6.0 * (to.value - from.value).abs().max(1e-9))).sqrt().min(1.0);
                ((long as f64 * part) as i64).max(1)
            }
        };
        let mut at = from.at;
        while at < to.at {
            points.push((at, between(keys, at).unwrap_or(from.value)));
            at += step;
        }
    }
    points.extend(keys.last().map(|key| (key.at, key.value)));
    points
}

impl Placed<'_> {
    /// Where it is at each of its pictures. Empty when it is just in the frame.
    pub fn poses(&self) -> Vec<Pose> {
        let poses = poses(self.item, self.media, 0..self.item.length);
        if self.item.is_moving() || poses.iter().any(|pose| *pose != Pose::STILL) { poses } else { Vec::new() }
    }
}

impl Writing<'_> {
    /// Where it is at each of its pictures. Empty when it only has a place.
    pub fn poses(&self) -> Vec<Pose> {
        if self.item.is_plain() {
            return Vec::new();
        }
        let first = self.start.saturating_sub(self.item.start);
        poses(self.item, &NO_FILE, first..first + (self.end - self.start))
    }
}

fn poses(item: &Item, media: &Media, pictures: std::ops::Range<u32>) -> Vec<Pose> {
    pictures.map(|picture| item.pose(media, picture)).collect()
}

impl Timeline {
    /// An item, and a picture of the video in the count of its keys.
    fn key_at(&self, id: &str, at: u32) -> Result<(usize, i64), Refused> {
        let place = self.items.iter().position(|item| item.id == id).ok_or(Refused::NoItem)?;
        let placed = self.placed();
        // captions stay where they are
        let part = placed.iter().find(|part| part.item.id == id).ok_or(Refused::NotMovable)?;
        if at < part.start || part.end() <= at {
            return Err(Refused::NotThere);
        }
        Ok((place, part.item.first(part.media.frames > 0) + i64::from(at - part.start)))
    }

    /// Sets values at one picture. Without any, only how it goes on from there changes.
    pub(crate) fn set_key(&mut self, id: &str, at: u32, values: &Values, ease: Option<Ease>) -> Result<(), Refused> {
        let (place, at) = self.key_at(id, at)?;
        let item = &mut self.items[place];
        if values.each().any(|(property, _)| !can_change(item, property)) {
            return Err(Refused::NotMovable);
        }
        for (property, value) in values.each() {
            let old =
                item.keys.get(&property).and_then(|keys| keys.iter().rfind(|key| key.at <= at)).map(|key| key.ease);
            let value = property.within(value).ok_or(Refused::NotMovable)?;
            item.put_key(property, Key { at, value, ease: ease.or(old).unwrap_or_default() });
        }
        if let (None, Some(ease)) = (values.each().next(), ease) {
            let mut there = item.keys.values_mut().flatten().filter(|key| key.at == at).peekable();
            there.peek().ok_or(Refused::NoKey)?;
            there.for_each(|key| key.ease = ease);
        }
        let of_place = PLACE.iter().any(|property| values.each().any(|(set, _)| set == *property));
        if of_place || values.each().next().is_none() {
            item.is_changed_by_hand();
        }
        if item.keys.values().any(|keys| keys.len() > MOST_KEYS) { Err(Refused::Full) } else { Ok(()) }
    }

    /// Moves everything that has a key at one picture to another one.
    pub(crate) fn move_key(&mut self, id: &str, at: u32, to: u32) -> Result<(), Refused> {
        let ((place, at), (_, to)) = (self.key_at(id, at)?, self.key_at(id, to)?);
        let item = &mut self.items[place];
        let mut moved = Vec::new();
        for (property, keys) in &mut item.keys {
            moved.extend(keys.extract_if(.., |key| key.at == at).map(|key| (*property, Key { at: to, ..key })));
        }
        if moved.is_empty() {
            return Err(Refused::NoKey);
        }
        let of_place = moved.iter().any(|(property, _)| PLACE.contains(property));
        moved.into_iter().for_each(|(property, key)| item.put_key(property, key));
        if of_place {
            item.is_changed_by_hand();
        }
        Ok(())
    }

    /// Takes the keys at one picture away, or only that of one property. The last one leaves its value.
    pub(crate) fn delete_key(&mut self, id: &str, at: u32, only: Option<Property>) -> Result<(), Refused> {
        let (place, at) = self.key_at(id, at)?;
        let item = &mut self.items[place];
        let mut left = Vec::new();
        let mut is_there = false;
        for (property, keys) in item.keys.iter_mut().filter(|(property, _)| only.is_none_or(|only| only == **property))
        {
            let Some(i) = keys.iter().position(|key| key.at == at) else { continue };
            is_there = true;
            let key = keys.remove(i);
            if keys.is_empty() {
                left.push((*property, key.value));
            }
        }
        for (property, value) in left {
            item.keys.remove(&property);
            *item.still_mut(property) = value;
        }
        if !is_there {
            return Err(Refused::NoKey);
        }
        if only.is_none_or(|only| PLACE.contains(&only)) {
            item.is_changed_by_hand();
        }
        Ok(())
    }

    /// Gives items a movement, or takes all of it away.
    pub(crate) fn animate(&mut self, ids: &[String], motion: Option<Motion>) -> Result<(), Refused> {
        for id in ids {
            let place = self.items.iter().position(|item| item.id == *id).ok_or(Refused::NoItem)?;
            let has_pictures = self.file_of(&self.items[place]).ok_or(Refused::NoMedia)?.frames > 0;
            let item = &mut self.items[place];
            if !can_change(item, Property::Scale) {
                return Err(Refused::NotMovable);
            }
            match motion {
                Some(motion) => {
                    item.animate(motion, has_pictures);
                    if !matches!(motion, Motion::FadeIn | Motion::FadeOut) {
                        item.is_changed_by_hand();
                    }
                }
                // how loud it is has nothing to do with it
                None => {
                    item.unfollow();
                    item.keys.retain(|property, _| *property == Property::Volume);
                }
            }
            item.tidy_keys();
        }
        Ok(())
    }
}
