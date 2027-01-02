//! The timeline of a video: what is shown and heard, and when. Hands and agents change it with the same commands.
//!
//! Nothing here reads a file or starts a program. Times are whole pictures, [`FPS`] in a second, so that cuts never
//! drift.

mod captions;
mod change;
mod clicks;
mod command;
mod follow;
mod history;
mod keys;
mod limits;
mod picture;
mod redact;
mod rows;
mod scenes;
mod shape;
mod sounds;
mod speed;
mod text;
mod transition;
mod voice;
mod words;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use captions::{Caption, CaptionLook, Line, Word, Writing, captions_of};
pub use change::Refused;
pub use clicks::{Click, Follow, Strength, View, follow_clicks};
pub use command::{Command, Look, Order};
pub use history::History;
pub use keys::{Ease, Key, Keys, Motion, Pose, Property, Values};
pub use limits::{LONGEST_FILE, SHORTEST};
pub use picture::{Behind, Crop, Filter, PictureLook, Tone, ToneLook};
pub use redact::{Bleep, BleepStyle, DEFAULT_BLUR_STRENGTH, FaceBlur, FaceBlurMode, match_bleep_words};
pub use rows::RowLook;
pub use scenes::{Page, PageScene};
pub use shape::{Dash, Figure, Shape, ShapeLook};
pub use sounds::{Level, PageLevels, PageSound};
pub use speed::Speed;
pub use text::{Align, Color, Font, Style, Text, TextLook};
pub use transition::{Crossing, Transition, Way};
pub use voice::ClearVoice;
pub use words::{
    CutOut, CutSpan, LONG_SILENCE, SILENCE_PAD, Silence, SpokenWord, Transcript, WordFix, WordFixes, apply_word_fixes,
    cut_fillers, cut_silences, cut_words, restore_cut, transcript_of,
};

/// Pictures in a second.
pub const FPS: u32 = 30;

/// Everything on the timeline of a video.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Timeline {
    /// Counts every change of the items.
    pub revision: u64,
    /// The files that can be used. They stay when nothing shows them, so that undo finds them.
    pub media: Vec<Media>,
    /// What is on it. Those on the main track are in the order they are shown.
    pub items: Vec<Item>,
    /// The number of the next id.
    pub next: u64,
    /// Words corrected by hand in heard speech, keyed by media id and original file picture.
    #[serde(default, skip_serializing_if = "WordFixes::is_empty")]
    pub fixes: WordFixes,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// What a file is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A film, maybe with sound.
    #[default]
    Video,
    /// A photo.
    Image,
    /// Only sound.
    Audio,
    /// A scene on the page an agent drew. It can stay longer than it is: its last picture is held then.
    Scene,
    /// Words on the picture. They have no file.
    Text,
    /// A drawn object. It has no file either.
    Shape,
}

/// How far the copy of a file is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Copy {
    /// It is there.
    #[default]
    Ready,
    /// It is being made.
    Running,
    /// It could not be made.
    Failed,
}

/// A file in the video's own folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Media {
    /// Its id.
    pub id: String,
    /// What it is.
    pub kind: Kind,
    /// Name of the copy, without its extension.
    pub clip: String,
    /// The file in the library. Empty for a sound that ships with the app.
    pub footage: String,
    /// The name the user knows.
    pub name: String,
    /// Length in pictures. 0 for a photo, which can stay as long as it has to.
    pub frames: u32,
    /// For a scene: its first picture on the page.
    #[serde(skip_serializing_if = "is_zero")]
    pub first: u32,
    /// Whether there is something to hear.
    pub sound: bool,
    /// Width in pixels.
    #[serde(rename = "w")]
    pub width: u32,
    /// Height in pixels.
    #[serde(rename = "h")]
    pub height: u32,
    /// Whether a photo has clear parts. Then there is a second copy that has them.
    #[serde(skip_serializing_if = "is_not")]
    pub clear: bool,
    /// How far the copy is.
    pub copy: Copy,
    /// From 0 to 1, while the copy is made.
    pub progress: f64,
    /// Size of the copy in bytes. While it is made: about how large it will be.
    pub bytes: u64,
    /// Why there is no copy.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub problem: String,
    /// Where somebody clicked, when it is a recording of a screen. In order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub clicks: Vec<Click>,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_zero(number: &u32) -> bool {
    *number == 0
}

/// Where an item belongs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Track {
    /// The picture. Its items follow each other without gaps.
    #[default]
    Main,
    /// Music. It stays where it is when the picture changes.
    Music,
    /// Effects. They move with the picture they belong to.
    Effects,
    /// What lies over the picture: photos, words and objects, on as many rows as it takes. They move with the picture.
    /// Older versions had only words there.
    #[serde(alias = "text")]
    Layer,
    /// What is said in a file, written over the picture while it is heard.
    Captions,
}

/// The middle of the frame.
const MIDDLE: f64 = 0.5;

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_middle(place: &f64) -> bool {
    *place == MIDDLE
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_one(value: &f64) -> bool {
    *value == 1.0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_nothing(value: &f64) -> bool {
    *value == 0.0
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde asks for it")]
fn is_not(value: &bool) -> bool {
    !*value
}

/// How a picture fills the frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// No bars, the edges may be cut off.
    #[default]
    Fill,
    /// All of it. What lies behind it is seen around it.
    Fit,
}

/// A stretch of a file on the timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// Its id.
    pub id: String,
    /// Where it belongs.
    pub track: Track,
    /// On which row of layers it lies. The first one is right above the main track, a higher one lies on top of it.
    #[serde(skip_serializing_if = "is_zero")]
    pub row: u32,
    /// Whether nothing of its track or row is seen. Everything on it says the same, so that undo brings it back.
    #[serde(skip_serializing_if = "is_not")]
    pub hidden: bool,
    /// Whether nothing of its track or row is heard.
    #[serde(skip_serializing_if = "is_not")]
    pub silent: bool,
    /// Whether nothing on its track or row can be changed.
    #[serde(skip_serializing_if = "is_not")]
    pub locked: bool,
    /// The file.
    pub media: String,
    /// Its first picture in the video. On the main track the order decides, so this is 0 there.
    pub start: u32,
    /// The first picture of the file it uses, counted at its speed.
    pub from: u32,
    /// Length in pictures of the video.
    pub length: u32,
    /// How fast it is played.
    #[serde(skip_serializing_if = "Speed::is_usual")]
    pub speed: Speed,
    /// How it fills the frame.
    pub fit: Fit,
    /// 1 is as loud as the file, 0 to 2.
    pub volume: f64,
    /// Whether it is silent, whatever its volume.
    pub muted: bool,
    /// Whether it is quieter while somebody speaks in another one.
    #[serde(skip_serializing_if = "is_not")]
    pub steps_back: bool,
    /// How strongly steady noise is reduced and speech loudness is evened out.
    #[serde(skip_serializing_if = "ClearVoice::is_off")]
    pub clear_voice: ClearVoice,
    /// For a scene an agent drew: how loud voice and effects of the page are.
    #[serde(skip_serializing_if = "PageLevels::is_usual")]
    pub sounds: PageLevels,
    /// Pictures over which its sound comes in.
    pub fade_in: u32,
    /// Pictures over which its sound goes away.
    pub fade_out: u32,
    /// Where its middle is in the frame, from 0 at the left to 1 at the right.
    #[serde(skip_serializing_if = "is_middle")]
    pub x: f64,
    /// The same from the top to the bottom.
    #[serde(skip_serializing_if = "is_middle")]
    pub y: f64,
    /// How large it is. 1 is its own size.
    #[serde(skip_serializing_if = "is_one")]
    pub scale: f64,
    /// How far it is turned, in degrees.
    #[serde(skip_serializing_if = "is_nothing")]
    pub rotation: f64,
    /// How much of it is seen. At 0 it is not there.
    #[serde(skip_serializing_if = "is_one")]
    pub opacity: f64,
    /// What is cut off from its picture.
    #[serde(skip_serializing_if = "Crop::is_none")]
    pub crop: Crop,
    /// Whether left and right change places.
    #[serde(skip_serializing_if = "is_not")]
    pub mirror_x: bool,
    /// Whether up and down change places.
    #[serde(skip_serializing_if = "is_not")]
    pub mirror_y: bool,
    /// How round its corners are, from 0 to 1. At 1 the shorter side is half a circle.
    #[serde(skip_serializing_if = "is_nothing")]
    pub round: f64,
    /// What is seen where it does not reach.
    #[serde(skip_serializing_if = "Behind::is_black")]
    pub behind: Behind,
    /// Its colours.
    #[serde(skip_serializing_if = "Tone::is_none")]
    pub tone: Tone,
    /// Which of these values, or the volume, change while it lasts. They count instead of the ones above.
    #[serde(skip_serializing_if = "Keys::is_empty")]
    pub keys: Keys,
    /// Whether those of its place and size follow the clicks in its file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub follows: Option<Follow>,
    /// How it comes after the one before it on the main track. Without it: at once.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition: Option<Transition>,
    /// What it says, for a text or a caption.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Text>,
    /// What is drawn, for an object.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shape: Option<Shape>,
    /// When its words are said, on the caption track.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<Caption>,
    /// Stretches of this item's audio replaced with a bleep tone or clean mute, in original source file pictures.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bleeps: Vec<Bleep>,
    /// Face blur redaction applied to this clip or photo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face_blur: Option<FaceBlur>,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Item {
    fn default() -> Self {
        Self {
            id: String::new(),
            track: Track::Main,
            row: 0,
            hidden: false,
            silent: false,
            locked: false,
            media: String::new(),
            start: 0,
            from: 0,
            length: 0,
            speed: Speed::USUAL,
            fit: Fit::Fill,
            volume: 1.0,
            muted: false,
            steps_back: false,
            clear_voice: ClearVoice::Off,
            sounds: PageLevels::default(),
            fade_in: 0,
            fade_out: 0,
            x: MIDDLE,
            y: MIDDLE,
            scale: 1.0,
            rotation: 0.0,
            opacity: 1.0,
            crop: Crop::default(),
            mirror_x: false,
            mirror_y: false,
            round: 0.0,
            behind: Behind::default(),
            tone: Tone::default(),
            keys: Keys::new(),
            follows: None,
            transition: None,
            text: None,
            shape: None,
            caption: None,
            bleeps: Vec::new(),
            face_blur: None,
            other: Map::new(),
        }
    }
}

/// An item with its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed<'a> {
    /// The item.
    pub item: &'a Item,
    /// Its file.
    pub media: &'a Media,
    /// Its first picture in the video.
    pub start: u32,
}

impl Placed<'_> {
    /// The picture after its last one.
    pub fn end(&self) -> u32 {
        self.start + self.item.length
    }

    /// How many of its pictures come from the file. After them the last one is held.
    pub fn moving(&self) -> u32 {
        if self.media.is_scene() {
            self.item.length.min(self.media.frames.saturating_sub(self.item.from)).max(1)
        } else {
            self.item.length
        }
    }

    /// Whether anything of it is heard.
    pub fn is_heard(&self) -> bool {
        self.media.sound && !self.item.muted && !self.item.silent && (self.item.volume > 0.0 || self.item.is_swelling())
    }
}

impl Timeline {
    /// The file with this id.
    pub fn media(&self, id: &str) -> Option<&Media> {
        self.media.iter().find(|media| media.id == id)
    }

    /// The file of an item. A text and an object have none, so they get an empty one.
    pub(crate) fn file_of(&self, item: &Item) -> Option<&Media> {
        if item.track != Track::Layer {
            self.media(&item.media)
        } else if item.text.is_some() {
            Some(&text::NO_FILE)
        } else if item.shape.is_some() {
            Some(&shape::NO_FILE)
        } else {
            self.media(&item.media)
        }
    }

    /// What lies over the main track and is seen, the lowest first.
    pub fn layers(&self) -> Vec<Placed<'_>> {
        let mut layers = self.placed();
        layers.retain(|part| part.item.track == Track::Layer && !part.item.hidden);
        layers.sort_by_key(|part| part.item.row);
        layers
    }

    /// Everything on it with its place, those on the main track first and in order. Captions have no place of their
    /// own, see [`Self::captions`].
    pub fn placed(&self) -> Vec<Placed<'_>> {
        let mut at = 0;
        let (main, others): (Vec<_>, Vec<_>) = {
            let placed = self.items.iter().filter(|item| item.track != Track::Captions);
            placed.partition(|item| item.track == Track::Main)
        };
        let main = main.into_iter().map(|item| {
            let start = at;
            at += item.length;
            (item, start)
        });
        let main: Vec<_> = main.collect();
        let all = main.into_iter().chain(others.into_iter().map(|item| (item, item.start)));
        all.filter_map(|(item, start)| Some(Placed { item, media: self.file_of(item)?, start })).collect()
    }

    /// Length of the video in pictures. The picture decides. Without one, the last sound does.
    pub fn frames(&self) -> u32 {
        let placed = self.placed();
        let main = placed.iter().filter(|placed| placed.item.track == Track::Main).map(Placed::end).max();
        main.or_else(|| placed.iter().map(Placed::end).max()).unwrap_or(0)
    }

    /// Length of the video in seconds.
    pub fn seconds(&self) -> f64 {
        f64::from(self.frames()) / f64::from(FPS)
    }

    /// Whether there is a picture to show.
    pub fn has_picture(&self) -> bool {
        self.items.iter().any(|item| item.track == Track::Main)
    }

    /// Adds a file. The answer is its id. A file that is there already is not added again.
    pub fn add_media(&mut self, media: Media) -> String {
        if let Some(known) = self.media.iter().find(|known| known.clip == media.clip) {
            return known.id.clone();
        }
        let id = self.new_id('m');
        self.media.push(Media { id: id.clone(), ..media });
        id
    }

    fn new_id(&mut self, letter: char) -> String {
        self.next += 1;
        format!("{letter}{}", self.next)
    }
}
