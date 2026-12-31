//! Words on the picture: what they say, how they look, and where they are.

use std::{fmt, sync::LazyLock};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use serde_json::{Map, Value};

use crate::{CaptionLook, Item, Kind, Media, Refused, is_nothing, is_one};

/// The most characters of one text.
const LONGEST: usize = 600;
/// The most lines the user can start in one text.
const MOST_LINES: usize = 20;
/// The smallest and the largest letters.
const SIZES: (f64, f64) = (16.0, 600.0);
/// The narrowest and the widest a text may be, as a part of the frame.
const WIDTHS: (f64, f64) = (0.1, 1.0);
const SPACINGS: (f64, f64) = (-0.05, 0.5);
const LEADINGS: (f64, f64) = (0.7, 2.0);

/// Text has no file. This stands in for one.
pub(crate) static NO_FILE: LazyLock<Media> = LazyLock::new(|| Media { kind: Kind::Text, ..Media::default() });

/// A colour, written as `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Color(pub [u8; 3]);

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [red, green, blue] = self.0;
        write!(f, "#{red:02x}{green:02x}{blue:02x}")
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = String::deserialize(deserializer)?;
        let digits = code.strip_prefix('#').filter(|digits| digits.len() == 6);
        let number = digits.and_then(|digits| u32::from_str_radix(digits, 16).ok());
        let [_, red, green, blue] =
            number.ok_or_else(|| D::Error::custom("a colour is written like #ffffff"))?.to_be_bytes();
        Ok(Self([red, green, blue]))
    }
}

/// The fonts that can be chosen. Every one has all Vietnamese letters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Font {
    /// Be Vietnam Pro, extra bold.
    #[default]
    BeVietnam,
    /// Be Vietnam Pro, medium.
    BeVietnamMedium,
    /// Anton, tall and narrow.
    Anton,
    /// Phudu, as heavy as it gets.
    Phudu,
    /// Fraunces, with serifs.
    Fraunces,
    /// Space Grotesk, bold.
    SpaceGrotesk,
    /// Patrick Hand, as if written by hand.
    PatrickHand,
    /// JetBrains Mono, every letter as wide as the others.
    JetBrainsMono,
}

impl Font {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 8] = [
        Self::BeVietnam,
        Self::BeVietnamMedium,
        Self::Anton,
        Self::Phudu,
        Self::Fraunces,
        Self::SpaceGrotesk,
        Self::PatrickHand,
        Self::JetBrainsMono,
    ];

    /// Its name for people.
    pub fn name(self) -> &'static str {
        match self {
            Self::BeVietnam => "Be Vietnam Pro",
            Self::BeVietnamMedium => "Be Vietnam Pro Medium",
            Self::Anton => "Anton",
            Self::Phudu => "Phudu",
            Self::Fraunces => "Fraunces",
            Self::SpaceGrotesk => "Space Grotesk",
            Self::PatrickHand => "Patrick Hand",
            Self::JetBrainsMono => "JetBrains Mono",
        }
    }

    /// Its file in the folder of the page's scripts.
    pub fn file(self) -> &'static str {
        match self {
            Self::BeVietnam => "BeVietnamPro-ExtraBold.ttf",
            Self::BeVietnamMedium => "BeVietnamPro-Medium.ttf",
            Self::Anton => "Anton.ttf",
            Self::Phudu => "Phudu.ttf",
            Self::Fraunces => "Fraunces.ttf",
            Self::SpaceGrotesk => "SpaceGrotesk.ttf",
            Self::PatrickHand => "PatrickHand-Regular.ttf",
            Self::JetBrainsMono => "JetBrainsMono.ttf",
        }
    }

    /// How heavy it is drawn, for a font that can be anything between thin and heavy.
    pub fn weight(self) -> Option<u16> {
        match self {
            Self::Phudu => Some(900),
            Self::Fraunces => Some(600),
            Self::SpaceGrotesk | Self::JetBrainsMono => Some(700),
            Self::BeVietnam | Self::BeVietnamMedium | Self::Anton | Self::PatrickHand => None,
        }
    }
}

/// On which side the lines of a text are even.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// Left.
    Left,
    /// Around the middle.
    #[default]
    Center,
    /// Right.
    Right,
}

/// Looks to start from. Everything about them can be changed afterwards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// White with a dark edge, readable on any picture.
    #[default]
    Title,
    /// White, with nothing around it.
    Plain,
    /// Dark on a white box.
    Label,
    /// Tall yellow letters with a dark edge.
    Poster,
    /// White serifs on a dark box.
    Quote,
    /// Written by hand on a yellow note.
    Note,
}

pub(crate) const WHITE: Color = Color([0xff; 3]);
pub(crate) const DARK: Color = Color([0x14, 0x13, 0x12]);
pub(crate) const YELLOW: Color = Color([0xf8, 0xc9, 0x3a]);

impl Style {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 6] = [Self::Title, Self::Plain, Self::Label, Self::Poster, Self::Quote, Self::Note];

    /// Words that look like this.
    pub fn text(self, words: &str) -> Text {
        let (font, size, color, background, outline) = match self {
            Self::Title => (Font::BeVietnam, 88.0, WHITE, None, Some(DARK)),
            Self::Plain => (Font::BeVietnamMedium, 72.0, WHITE, None, None),
            Self::Label => (Font::BeVietnamMedium, 56.0, DARK, Some(WHITE), None),
            Self::Poster => (Font::Anton, 150.0, YELLOW, None, Some(DARK)),
            Self::Quote => (Font::Fraunces, 68.0, WHITE, Some(DARK), None),
            Self::Note => (Font::PatrickHand, 76.0, DARK, Some(YELLOW), None),
        };
        Text { words: words.to_owned(), font, size, color, background, outline, ..Text::default() }
    }
}

/// Words on the picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Text {
    /// What it says. A new line starts where the user started one, and where the words no longer fit.
    pub words: String,
    /// The font.
    pub font: Font,
    /// How large the letters are, in pixels of a frame whose shorter side has 1080.
    pub size: f64,
    /// The colour of the letters.
    pub color: Color,
    /// The colour of the box behind them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<Color>,
    /// The colour of the edge around the letters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Color>,
    /// The colour of the soft shadow under all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<Color>,
    /// More room from letter to letter, as a part of their size. Below 0 they are closer.
    #[serde(skip_serializing_if = "is_nothing")]
    pub spacing: f64,
    /// From one line to the next. 1 is the usual one.
    #[serde(skip_serializing_if = "is_one")]
    pub leading: f64,
    /// On which side its lines are even.
    pub align: Align,
    /// How wide its lines may get, as a part of the frame's width.
    pub width: f64,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            words: String::new(),
            font: Font::default(),
            size: 88.0,
            color: WHITE,
            background: None,
            outline: None,
            shadow: None,
            spacing: 0.0,
            leading: 1.0,
            align: Align::default(),
            width: 0.86,
            other: Map::new(),
        }
    }
}

/// What changes about a text. What is missing stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextLook {
    /// Other words.
    pub words: Option<String>,
    /// One of the looks to start from. It sets font, colour, box and edge.
    pub style: Option<Style>,
    /// One of the looks for captions. It also sets the size and how many words are seen at once.
    pub caption: Option<CaptionLook>,
    /// The font.
    pub font: Option<Font>,
    /// How large the letters are.
    pub size: Option<f64>,
    /// The colour of the letters.
    pub color: Option<Color>,
    /// The colour of the box. `null`: no box.
    #[serde(deserialize_with = "given")]
    pub background: Option<Option<Color>>,
    /// The colour of the edge. `null`: no edge.
    #[serde(deserialize_with = "given")]
    pub outline: Option<Option<Color>>,
    /// The colour of the shadow. `null`: no shadow.
    #[serde(deserialize_with = "given")]
    pub shadow: Option<Option<Color>>,
    /// More room between letters, -0.05 to 0.5 of their size.
    pub spacing: Option<f64>,
    /// From one line to the next, 0.7 to 2. 1 is the usual one.
    pub leading: Option<f64>,
    /// On which side its lines are even.
    pub align: Option<Align>,
    /// How wide its lines may get, 0.1 to 1.
    pub width: Option<f64>,
    /// Where its middle is, from 0 at the left to 1 at the right.
    pub x: Option<f64>,
    /// Where its middle is, from 0 at the top to 1 at the bottom.
    pub y: Option<f64>,
    /// For a caption: how many words are seen at once. 0: all of them.
    pub at_once: Option<u8>,
    /// For a caption: the colour of the word that is being said. `null`: like the others.
    #[serde(deserialize_with = "given")]
    pub light: Option<Option<Color>>,
}

/// Tells `null` from nothing at all.
fn given<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<Color>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

impl TextLook {
    /// Changes a text and where it is.
    pub(crate) fn change(&self, item: &mut Item) -> Result<(), Refused> {
        if *self == Self::default() {
            return Ok(());
        }
        let only_captions = self.caption.is_some() || self.at_once.is_some() || self.light.is_some();
        if only_captions && item.caption.is_none() {
            return Err(Refused::NoCaption);
        }
        if let Some(words) = self.words.as_ref().filter(|_| item.caption.is_some()) {
            item.say(tidy_words(words));
        }
        if let Some(caption) = &mut item.caption {
            let (at_once, light) = self.caption.map_or((caption.at_once, caption.light), CaptionLook::pace);
            caption.at_once = self.at_once.unwrap_or(at_once);
            caption.light = self.light.unwrap_or(light);
        }
        let text = item.text.as_mut().ok_or(Refused::NoText)?;
        if let Some(look) = self.caption {
            let Text { font, size, color, background, outline, .. } = look.text("");
            (text.font, text.size, text.color) = (font, size, color);
            (text.background, text.outline, text.shadow) = (background, outline, None);
        }
        if let Some(style) = self.style {
            let Text { font, color, background, outline, .. } = style.text("");
            (text.font, text.color, text.background, text.outline) = (font, color, background, outline);
            text.shadow = None;
        }
        if let Some(words) = &self.words {
            text.words.clone_from(words);
        }
        text.font = self.font.unwrap_or(text.font);
        text.size = self.size.unwrap_or(text.size);
        text.color = self.color.unwrap_or(text.color);
        text.background = self.background.unwrap_or(text.background);
        text.outline = self.outline.unwrap_or(text.outline);
        text.shadow = self.shadow.unwrap_or(text.shadow);
        text.spacing = self.spacing.unwrap_or(text.spacing);
        text.leading = self.leading.unwrap_or(text.leading);
        text.align = self.align.unwrap_or(text.align);
        text.width = self.width.unwrap_or(text.width);
        item.x = self.x.unwrap_or(item.x);
        item.y = self.y.unwrap_or(item.y);
        if item.text.as_mut().is_some_and(Text::tidy) { Ok(()) } else { Err(Refused::NoWords) }
    }
}

impl Text {
    /// Puts everything within what can be drawn. False: there is nothing to read.
    fn tidy(&mut self) -> bool {
        self.words = tidy_words(&self.words);
        let within =
            |n: f64, (least, most): (f64, f64), usual| if n.is_finite() { n.clamp(least, most) } else { usual };
        self.size = within(self.size, SIZES, 88.0);
        self.width = within(self.width, WIDTHS, 0.86);
        self.spacing = within(self.spacing, SPACINGS, 0.0);
        self.leading = within(self.leading, LEADINGS, 1.0);
        !self.words.is_empty()
    }
}

/// Words as they can be drawn.
fn tidy_words(words: &str) -> String {
    let seen = words.replace("\r\n", "\n").replace('\t', " ");
    let seen: String = seen.chars().filter(|c| *c == '\n' || !c.is_control()).take(LONGEST).collect();
    seen.trim().split('\n').take(MOST_LINES).collect::<Vec<_>>().join("\n")
}
