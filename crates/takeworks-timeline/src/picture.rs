//! What is done to the picture of a clip or a photo itself, before it is put into the frame: which part of it is seen,
//! its corners, its colours, and what lies behind it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{Color, Item, Kind, Media, Refused, Track};

/// The least that is left of a side, as a part of it.
const LEAST: f64 = 0.05;
/// How much of red, green and blue makes something bright.
const BRIGHTNESS: [f64; 3] = [0.2126, 0.7152, 0.0722];

/// How much is cut off on every side, as a part of the whole picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Crop {
    /// On the left.
    pub left: f64,
    /// At the top.
    pub top: f64,
    /// On the right.
    pub right: f64,
    /// At the bottom.
    pub bottom: f64,
}

impl Crop {
    /// Whether all of the picture is left.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    /// Puts it within a picture of this size. A film keeps colours for two pixels together, so only even ones are cut.
    fn within(self, width: u32, height: u32) -> Self {
        let side = |first: f64, second: f64, pixels: u32| {
            let part = |cut: f64, most: f64| if cut.is_finite() { cut.clamp(0.0, most) } else { 0.0 };
            let first = part(first, 1.0 - LEAST);
            let second = part(second, 1.0 - LEAST - first);
            let pairs = f64::from(pixels / 2);
            let even = |cut: f64| if pairs > 0.0 { (cut * pairs + 1e-6).floor() / pairs } else { cut };
            (even(first), even(second))
        };
        let ((left, right), (top, bottom)) = (side(self.left, self.right, width), side(self.top, self.bottom, height));
        Self { left, top, right, bottom }
    }
}

/// What is seen where a picture does not reach.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// A colour.
    Color(Color),
    /// The picture itself, large and blurred.
    Blur,
}

impl Default for Behind {
    fn default() -> Self {
        Self::Color(Color([0; 3]))
    }
}

impl Behind {
    pub(crate) fn is_black(&self) -> bool {
        *self == Self::default()
    }
}

impl Serialize for Behind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Color(color) => color.serialize(serializer),
            Self::Blur => serializer.serialize_str("blur"),
        }
    }
}

impl<'de> Deserialize<'de> for Behind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        if value == "blur" {
            return Ok(Self::Blur);
        }
        Color::deserialize(serde::de::value::StringDeserializer::new(value)).map(Self::Color)
    }
}

/// The colours of a picture. Everything goes from -1 to 1, and 0 is as it was.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tone {
    /// Darker or lighter.
    pub light: f64,
    /// Flatter or stronger.
    pub contrast: f64,
    /// From no colours to strong ones.
    pub saturation: f64,
    /// Colder or warmer.
    pub warmth: f64,
}

impl Tone {
    /// Whether nothing changes.
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }

    fn within(self) -> Self {
        let part = |value: f64| if value.is_finite() { value.clamp(-1.0, 1.0) } else { 0.0 };
        Self {
            light: part(self.light),
            contrast: part(self.contrast),
            saturation: part(self.saturation),
            warmth: part(self.warmth),
        }
    }

    /// How much of the old red, green and blue is in the new red, green and blue, and what is added. All from 0 to 1.
    /// `lib/look.ts` has the same formula for the window. No factor is ever 4 or more.
    pub fn matrix(&self) -> [[f64; 4]; 3] {
        let contrast = 1.0 + 0.4 * self.contrast;
        let light = (0.6 * self.light).exp2() * contrast;
        let colour = 1.0 + self.saturation * if self.saturation > 0.0 { 0.6 } else { 1.0 };
        let warmth = [1.0 + 0.15 * self.warmth, 1.0, 1.0 - 0.15 * self.warmth];
        std::array::from_fn(|to| {
            let part = |from: usize| {
                let own = if from == to { colour } else { 0.0 };
                light * warmth[to] * (own + (1.0 - colour) * BRIGHTNESS[from])
            };
            [part(0), part(1), part(2), 0.5 - 0.5 * contrast]
        })
    }
}

/// Colours that are ready.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    /// As it was.
    None,
    /// Strong and clear.
    Vivid,
    /// Like late sun.
    Warm,
    /// Like early morning.
    Cool,
    /// Light and gentle.
    Soft,
    /// Like an old print.
    Faded,
    /// Black and white.
    Mono,
}

impl Filter {
    /// All that change something, in the order they are offered.
    pub const ALL: [Self; 6] = [Self::Vivid, Self::Warm, Self::Cool, Self::Soft, Self::Faded, Self::Mono];

    /// What it sets.
    pub fn tone(self) -> Tone {
        let (light, contrast, saturation, warmth) = match self {
            Self::None => (0.0, 0.0, 0.0, 0.0),
            Self::Vivid => (0.05, 0.3, 0.5, 0.0),
            Self::Warm => (0.05, 0.1, 0.1, 0.6),
            Self::Cool => (0.0, 0.1, 0.0, -0.6),
            Self::Soft => (0.15, -0.35, -0.15, 0.15),
            Self::Faded => (0.1, -0.6, -0.4, 0.2),
            Self::Mono => (0.0, 0.3, -1.0, 0.0),
        };
        Tone { light, contrast, saturation, warmth }
    }
}

/// What changes about the colours. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToneLook {
    /// Darker or lighter.
    pub light: Option<f64>,
    /// Flatter or stronger.
    pub contrast: Option<f64>,
    /// From no colours to strong ones.
    pub saturation: Option<f64>,
    /// Colder or warmer.
    pub warmth: Option<f64>,
}

/// What changes about a picture. What is missing stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureLook {
    /// What is cut off.
    pub crop: Option<Crop>,
    /// Whether left and right change places.
    pub mirror_x: Option<bool>,
    /// Whether up and down change places.
    pub mirror_y: Option<bool>,
    /// How round its corners are, from 0 to 1.
    pub round: Option<f64>,
    /// What lies behind it: a colour, or `blur`.
    pub behind: Option<Behind>,
    /// Colours that are ready.
    pub filter: Option<Filter>,
    /// The colours.
    pub tone: Option<ToneLook>,
}

impl PictureLook {
    pub(crate) fn change(&self, item: &mut Item, media: &Media) -> Result<(), Refused> {
        if *self == Self::default() {
            return Ok(());
        }
        let is_round = Self { round: self.round, ..Self::default() } == *self;
        let is_file = matches!(item.track, Track::Main | Track::Layer) && item.text.is_none() && item.shape.is_none();
        // an object is drawn round in the first place
        if !is_file && !(is_round && item.shape.is_some()) {
            return Err(Refused::NoPicture);
        }
        if item.track == Track::Layer && self.behind.is_some() {
            return Err(Refused::NothingBehind);
        }
        // the page of a scene is drawn by the agent, so its parts are changed there
        let is_cut = self.crop.is_some() || self.mirror_x.is_some() || self.mirror_y.is_some();
        if media.kind == Kind::Scene && (is_cut || self.behind == Some(Behind::Blur)) {
            return Err(Refused::DrawnScene);
        }
        item.crop = self.crop.unwrap_or(item.crop);
        item.mirror_x = self.mirror_x.unwrap_or(item.mirror_x);
        item.mirror_y = self.mirror_y.unwrap_or(item.mirror_y);
        item.round = self.round.unwrap_or(item.round);
        item.behind = self.behind.unwrap_or(item.behind);
        item.tone = self.filter.map_or(item.tone, Filter::tone);
        if let Some(tone) = self.tone {
            item.tone = Tone {
                light: tone.light.unwrap_or(item.tone.light),
                contrast: tone.contrast.unwrap_or(item.tone.contrast),
                saturation: tone.saturation.unwrap_or(item.tone.saturation),
                warmth: tone.warmth.unwrap_or(item.tone.warmth),
            };
        }
        Ok(())
    }
}

impl Item {
    pub(crate) fn tidy_picture(&mut self, media: &Media) {
        self.crop = self.crop.within(media.width, media.height);
        self.round = if self.round.is_finite() { self.round.clamp(0.0, 1.0) } else { 0.0 };
        self.tone = self.tone.within();
    }
}
