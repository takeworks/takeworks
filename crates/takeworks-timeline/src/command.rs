//! What can be asked of a timeline.

use serde::{Deserialize, Serialize};

use crate::{
    BleepStyle, ClearVoice, CutSpan, Ease, FaceBlurMode, Figure, Fit, Motion, PageSound, PictureLook, Property,
    RowLook, ShapeLook, Speed, Strength, TextLook, Track, Values, Way, WordFix,
};

/// One change. Places and lengths are in pictures.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Command {
    /// Puts a file on a track.
    Add {
        /// The file.
        media: String,
        /// Where. Without it a sound goes to the effects.
        #[serde(default)]
        track: Option<Track>,
        /// Place on the main track, counted from 0. Without it: the end.
        #[serde(default)]
        index: Option<usize>,
        /// First picture in the video, for a sound or a layer.
        #[serde(default)]
        start: u32,
        /// For a layer: its row, counted from 1. Without it, it lies on top of what is there.
        #[serde(default)]
        row: Option<u32>,
        /// For a layer: whether it gets a new row right above that one. Above row 0 is right over the main track.
        #[serde(default)]
        new_row: bool,
    },
    /// Draws an object on the picture.
    AddShape {
        /// What it is.
        figure: Figure,
        /// First picture in the video.
        #[serde(default)]
        start: u32,
        /// How many pictures. Without it: three seconds.
        #[serde(default)]
        length: Option<u32>,
        /// Its row, as for `Add`.
        #[serde(default)]
        row: Option<u32>,
        /// As for `Add`.
        #[serde(default)]
        new_row: bool,
        /// How it looks, and where it is.
        #[serde(flatten)]
        look: Box<Look>,
    },
    /// Writes something on the picture.
    AddText {
        /// First picture in the video.
        #[serde(default)]
        start: u32,
        /// How many pictures. Without it: three seconds.
        #[serde(default)]
        length: Option<u32>,
        /// Its row, as for `Add`.
        #[serde(default)]
        row: Option<u32>,
        /// As for `Add`.
        #[serde(default)]
        new_row: bool,
        /// What it says, how it looks, and where it is.
        #[serde(flatten)]
        text: TextLook,
    },
    /// Puts an item somewhere else.
    Move {
        /// The item.
        id: String,
        /// Its new place on the main track, counted without itself.
        #[serde(default)]
        index: Option<usize>,
        /// Its new first picture, for a sound or a layer.
        #[serde(default)]
        start: Option<u32>,
        /// Another track. A sound can go to the other one for sounds. A clip or a photo can go from the main track to
        /// the layers and back.
        #[serde(default)]
        track: Option<Track>,
        /// For a layer: another row, as for `Add`.
        #[serde(default)]
        row: Option<u32>,
        /// As for `Add`.
        #[serde(default)]
        new_row: bool,
    },
    /// Changes what lies on top of what.
    Order {
        /// The layers.
        ids: Vec<String>,
        /// Where they go.
        to: Order,
    },
    /// Hides, silences or locks a track, or a row of layers.
    Row {
        /// The track.
        #[serde(default)]
        track: Track,
        /// For layers: which row, counted from 1.
        #[serde(default)]
        row: u32,
        /// What changes.
        #[serde(flatten)]
        look: RowLook,
    },
    /// Changes how loud a part of the page an agent drew is, in all of its scenes.
    PageSound {
        /// Which part.
        part: PageSound,
        /// 0 to 2.
        #[serde(default)]
        volume: Option<f64>,
        /// Whether it is silent.
        #[serde(default)]
        silent: Option<bool>,
    },
    /// Changes which part of the file is used. A sound that begins later in its file also starts later in the video.
    /// A photo, a text or an object over the picture has no pictures of its own, so it says with `start` where it begins.
    Trim {
        /// The item.
        id: String,
        /// First picture of the file, counted at the speed of the item. For a photo and for text it does not matter.
        #[serde(default)]
        from: u32,
        /// How many pictures.
        length: u32,
        /// For a photo, a text or an object over the picture: its new first picture in the video.
        #[serde(default)]
        start: Option<u32>,
    },
    /// Plays clips and sounds faster or slower. A voice stays as high as it is.
    Speed {
        /// The items.
        ids: Vec<String>,
        /// How many times as fast as it was recorded, from 0.25 to 4.
        speed: Speed,
    },
    /// Says how items on the main track come after the one before them. The length of the video stays the same.
    Transition {
        /// The items that come.
        ids: Vec<String>,
        /// What is seen. Without it: what it was, or a fade.
        #[serde(default)]
        way: Option<Way>,
        /// How many pictures it takes, from 6 to 60. Without it: what it was, or 16.
        #[serde(default)]
        length: Option<u32>,
        /// Whether the sound of both sides blends over the transition. Without it: what it was, or true.
        #[serde(default)]
        blend_sound: Option<bool>,
    },
    /// Cuts an item in two. A caption is cut between two words.
    Split {
        /// The item.
        id: String,
        /// The picture of the video at which the second half begins.
        at: u32,
    },
    /// Writes a caption for something that is said at this place.
    AddCaption {
        /// First picture in the video.
        start: u32,
        /// How many pictures. Without it: two seconds.
        #[serde(default)]
        length: Option<u32>,
        /// What it says, and what is different from the other captions.
        #[serde(flatten)]
        text: TextLook,
    },
    /// Cuts a caption in two before one of its words.
    SplitCaption {
        /// The caption.
        id: String,
        /// The word, counted from 0.
        word: usize,
    },
    /// Makes one caption of several from the same file.
    JoinCaptions {
        /// The captions.
        ids: Vec<String>,
    },
    /// Takes items away.
    Delete {
        /// The items.
        ids: Vec<String>,
    },
    /// Puts a copy of each item right after it.
    Duplicate {
        /// The items.
        ids: Vec<String>,
    },
    /// Says what an item is at one picture. It goes there from the key before and on to the next one.
    Key {
        /// The item.
        id: String,
        /// The picture of the video.
        at: u32,
        /// How it goes on from there. Without values this changes the keys that are there.
        #[serde(default)]
        ease: Option<Ease>,
        /// Which values it has there.
        #[serde(flatten)]
        values: Values,
    },
    /// Moves the keys at one picture of the video to another one.
    MoveKey {
        /// The item.
        id: String,
        /// The picture they are at.
        at: u32,
        /// Where they go.
        to: u32,
    },
    /// Takes the keys at one picture of the video away.
    DeleteKey {
        /// The item.
        id: String,
        /// The picture.
        at: u32,
        /// Only that of this property.
        #[serde(default)]
        property: Option<Property>,
    },
    /// Gives items one of the movements that are ready, or none any more.
    Animate {
        /// The items.
        ids: Vec<String>,
        /// Which one. Without it: no movement.
        #[serde(default)]
        motion: Option<Motion>,
    },
    /// Lets recordings of a screen come closer where somebody clicked. What it leaves are keys like all others.
    FollowClicks {
        /// The items, on the main track.
        ids: Vec<String>,
        /// How close. Without it: not any more.
        #[serde(default)]
        strength: Option<Strength>,
        /// Whether points a hand set or changed may go.
        #[serde(default)]
        replace: bool,
        /// Width and height of the video. The app says it, whoever asks.
        #[serde(default)]
        frame: Option<(u32, u32)>,
    },
    /// Changes how items look and sound. A value that is set here is the same all the time.
    Set {
        /// The items.
        ids: Vec<String>,
        /// What changes.
        #[serde(flatten)]
        look: Look,
    },
    /// Cuts stretches of the video out by their pictures on the timeline, moving everything after them up.
    CutWords {
        /// Stretches to cut out, in whole pictures on the timeline.
        ranges: Vec<CutSpan>,
    },
    /// Corrects words that were heard wrong, keeping their times and updating untouched captions.
    FixWords {
        /// The words to correct.
        fixes: Vec<WordFix>,
    },
    /// Replaces stretches of audio on the timeline with a gentle 1 kHz tone or clean mute without shifting timing.
    Bleep {
        /// Stretches to bleep, in whole pictures on the timeline.
        #[serde(default)]
        ranges: Vec<CutSpan>,
        /// Tone (1 kHz) or clean mute.
        #[serde(default)]
        style: BleepStyle,
        /// Optional item IDs to restrict to (or clear). Empty means all audible items overlapping `ranges`.
        #[serde(default)]
        ids: Vec<String>,
        /// When true, removes existing bleeps on targeted items before applying `ranges`.
        #[serde(default)]
        clear: bool,
    },
    /// Blurs faces on video clips or photos (`all` faces, `others` to keep primary speaker sharp, or `off` to clear).
    BlurFaces {
        /// The clip or photo items (on main or layer track).
        ids: Vec<String>,
        /// Which faces to blur (`all`, `others`, or `off`/omitted to clear).
        #[serde(default)]
        mode: Option<FaceBlurMode>,
        /// Blur strength from 0.1 to 1.0 (default 0.6).
        #[serde(default)]
        strength: Option<f64>,
        /// Optional first picture in the video to start blurring.
        #[serde(default)]
        start: Option<u32>,
        /// Optional picture in the video after the last blurred picture.
        #[serde(default)]
        end: Option<u32>,
    },
}

impl Command {
    /// The same command for a video with this frame.
    #[must_use]
    pub fn in_frame(mut self, width: u32, height: u32) -> Self {
        if let Self::FollowClicks { frame, .. } = &mut self {
            *frame = Some((width, height));
        }
        self
    }
}

/// Where a layer goes among the others that are seen at the same time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Order {
    /// Over the next one.
    Forward,
    /// Under the next one.
    Backward,
    /// Over all of them.
    Front,
    /// Under all of them. The main track stays under every layer.
    Back,
}

/// How an item looks and sounds. What is missing stays as it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// How it fills the frame.
    pub fit: Option<Fit>,
    /// 0 to 2.
    pub volume: Option<f64>,
    /// 1 is its own size.
    pub scale: Option<f64>,
    /// Degrees, clockwise.
    pub rotation: Option<f64>,
    /// From 0 to 1.
    pub opacity: Option<f64>,
    /// Whether it is silent.
    pub muted: Option<bool>,
    /// Whether it is quieter while somebody speaks in another one.
    pub steps_back: Option<bool>,
    /// How strongly steady noise is reduced and speech loudness is evened out.
    pub clear_voice: Option<ClearVoice>,
    /// Pictures over which its sound comes in.
    pub fade_in: Option<u32>,
    /// Pictures over which its sound goes away.
    pub fade_out: Option<u32>,
    /// What changes about the picture of a clip or a photo itself.
    #[serde(flatten)]
    pub picture: Box<PictureLook>,
    /// What changes about an object.
    #[serde(flatten)]
    pub shape: ShapeLook,
    /// What changes about a text.
    #[serde(flatten)]
    pub text: TextLook,
}
