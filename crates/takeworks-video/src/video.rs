//! A video's file. Everything in it is optional, because older versions of the app did not write every field.
//! What this version does not know is kept in `other` and written back.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use takeworks_library::{ChosenTemplate, Snapshot};
use takeworks_timeline::Timeline;

use crate::{
    Clip, Edit, FootageReport, Frame, Language, Reply, SeenFile,
    progress::{StepName, Steps, Waiting, Work},
    request::{Request, ToolCall},
};

/// `null` means the same as a missing field.
pub(crate) fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(input: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(input)?.unwrap_or_default())
}

/// Empty fields are left out.
pub(crate) fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

/// Only what is not there is left out: pages count with a start of 0.
pub(crate) fn is_missing<T: Serialize>(value: &T) -> bool {
    serde_json::to_value(value).is_ok_and(|value| value.is_null())
}

macro_rules! lenient {
    ($(#[$outer:meta])* pub struct $name:ident { $($body:tt)* }) => {
        $crate::video::lenient! { skip "crate::video::is_missing", $(#[$outer])* pub struct $name { $($body)* } }
    };
    (sparse $(#[$outer:meta])* pub struct $name:ident { $($body:tt)* }) => {
        $crate::video::lenient! { skip "crate::video::is_default", $(#[$outer])* pub struct $name { $($body)* } }
    };
    (skip $skip:literal, $(#[$outer:meta])* pub struct $name:ident {
        $($(#[$inner:meta])* pub $field:ident: $kind:ty,)*
    }) => {
        $(#[$outer])*
        #[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        pub struct $name {
            $(
                $(#[$inner])*
                #[serde(
                    deserialize_with = "crate::video::or_default",
                    skip_serializing_if = $skip
                )]
                pub $field: $kind,
            )*
            /// Fields this version does not know. They are kept as they are.
            #[serde(flatten)]
            pub other: serde_json::Map<String, serde_json::Value>,
        }
    };
}
pub(crate) use lenient;

lenient! {
    sparse
    /// One video.
    pub struct Video {
        /// Folder name.
        pub id: String,
        /// Title.
        pub name: String,
        /// The request, as the agents see it.
        pub idea: String,
        /// The request as typed, with template tags.
        pub idea_shown: String,
        /// Language spoken in the video.
        pub language: Option<String>,
        /// Frame shape, such as `9x16`.
        pub aspect: Option<String>,
        /// Seconds.
        pub duration: f64,
        /// Seconds since 1970.
        pub created: f64,
        /// Project id.
        pub project: Option<String>,
        /// Sentences of the narration.
        pub script: Vec<String>,
        /// Sentences with their times.
        pub sentences: Vec<Sentence>,
        /// Templates in use.
        pub templates: Vec<ChosenTemplate>,
        /// Style the video started with.
        pub style: Option<VideoStyle>,
        /// The conversation.
        pub messages: Vec<Message>,
        /// Scenes, once drawn.
        pub scenes: Vec<Scene>,
        /// Scenes the user locked.
        pub locked: Vec<Locked>,
        /// Things asked for before the drawing started.
        pub instructions: Vec<String>,
        /// Changes made by hand.
        pub manual_edits: Vec<Edit>,
        /// Older videos mentioned with `@`.
        pub mentions: Vec<Mention>,
        /// Documents the user attached.
        pub documents: Vec<Document>,
        /// Pictures the user gave.
        pub pictures: Vec<Picture>,
        /// Files from the library placed in this video.
        pub footage: Vec<Clip>,
        /// Files chosen from the folders the user named, before the narration was written.
        pub seen_footage: Vec<SeenFile>,
        /// Why files the user named could not be used, by name.
        pub left_out: BTreeMap<String, String>,
        /// Which of the user's files are in the video.
        pub footage_report: Option<FootageReport>,
        /// Whether it is cut from someone's footage instead of drawn.
        pub is_cut: bool,
        /// Whether it is a montage cut to the beat of music from footage links.
        pub is_beat: bool,
        /// Whether a speech cut asked for background music under the footage.
        pub cut_music: bool,
        /// Titles, key words and captions of a cut video.
        pub narration: Option<CutNarration>,
        /// Camera segments of a cut video: first frame, last frame, how many people.
        pub segments: Vec<(f64, f64, i64)>,
        /// Whether the user makes it without an agent. Nothing is planned, written, drawn or checked by one.
        pub by_hand: bool,
        /// What is shown and heard, for a video made of the user's own files.
        pub timeline: crate::StoredTimeline,
        /// Built-in fill-in skill slug when this video is filled from `values.json`.
        pub fill_in_skill: Option<String>,
        /// Whether 3D scenes were asked for.
        pub use_3d: bool,
        /// Satellite pictures prepared for it.
        pub globe: Option<Value>,
        /// Whether the user recorded the voice.
        pub recorded: bool,
        /// Whether the recording was replaced by another voice.
        pub voice_swapped: bool,
        /// Whether one agent session makes the whole video.
        pub in_session: bool,
        /// The video this one is another frame shape of.
        pub copied_from: Option<String>,
        /// Whether the sources were links the user gave.
        pub link: bool,
        /// Channel name to show on screen.
        pub channel: Option<String>,
        /// Where the user saved the MP4.
        pub saved: Option<String>,
        /// `auto`: goes on by itself. Otherwise it waits before it exports.
        pub mode: Mode,
        /// Length the person asked for, in seconds. A silent video spreads the spare time over the pauses.
        pub seconds: Option<f64>,
        /// The person was already asked about brand assets their request names but the project's brand lacks.
        pub brand_asked: bool,
        /// Another program that asked for this video.
        pub outside: Option<String>,
        /// Counts every change of this file.
        #[serde(rename = "v")]
        pub revision: u64,
        /// Counts every change of the picture.
        pub version: u64,

        /// The video a part was cut from.
        pub origin: Option<Origin>,
        /// The parts that were downloaded.
        #[serde(rename = "region")]
        pub parts: Vec<Part>,
        /// Pictures the user wants on top of the cut.
        pub visual_instructions: Vec<String>,
        /// What to look for while cutting.
        pub cut_instructions: Option<String>,
        /// What to tell the user once the cut is ready.
        pub answer: Option<String>,

        /// First and last word of each sentence of a recording.
        #[serde(rename = "passage")]
        pub passages: Vec<(usize, usize)>,
        /// The narration the user read from.
        pub source_script: Vec<String>,
        /// Number of the voice before the last swap.
        pub previous_voice: Option<u32>,
        /// Whether the swap did not reach the pictures yet.
        pub just_replaced: bool,

        /// How far each step is.
        pub steps: Steps,
        /// The step at work.
        pub current: Option<StepName>,
        /// Work between the steps, such as a change the user asked for.
        pub editing: Option<Work>,
        /// What the user has to do before it goes on.
        pub waiting: Option<Waiting>,
        /// Why it stopped.
        pub error: Option<String>,
        /// It stopped because the user has to say or change something. Trying again alone does not help.
        pub needs_user: bool,
        /// Whether the agent already chose what to do.
        pub tools_chosen: bool,
        /// The tools it chose, each with the step it fills.
        pub chosen_tools: Vec<(String, StepName)>,
        /// Steps after which the agent wants to look before it goes on.
        #[serde(rename = "view")]
        pub looks_after: Vec<StepName>,
        /// Tools that failed, and why.
        #[serde(rename = "record_script")]
        pub failures: Vec<String>,
        /// The step to stop after.
        pub until: Option<StepName>,
        /// A question to the user, answered with a click.
        pub request: Option<Request>,
        /// Calls to the user's own tools.
        pub tools: Vec<ToolCall>,

        /// Whether nothing has to be looked up.
        pub skip_sources: bool,
        /// Pages the narration rests on.
        pub sources: Vec<SourceLink>,
        /// What to look for, when that differs from the idea.
        pub topic: Option<String>,
        /// Sentences the sources do not support.
        pub doubts: Vec<Doubt>,
        /// Where each sentence comes from.
        pub citations: Vec<Value>,

        /// A narration the user gave word for word.
        pub given_script: Option<String>,
        /// How to say names the voice may not know.
        #[serde(rename = "read")]
        pub pronunciation: BTreeMap<String, Value>,
        /// Sentences changed last.
        pub changed: Vec<usize>,

        /// Whether there is no voice, only words and music.
        pub silent: bool,
        /// Voice of an English video.
        pub english_voice: Option<String>,
        /// ElevenLabs voice.
        pub eleven_voice: Option<String>,
        /// Echo of the voice, in dB.
        pub reverb: Option<f64>,
        /// Whether the user agreed to pay for the voice.
        pub voice_approved: bool,
        /// Sentences whose recording is not clear.
        pub recheck: Vec<usize>,
        /// Whether the narration changed after it was recorded.
        #[serde(rename = "retry")]
        pub must_record_again: bool,
        /// Whether the times changed after the pictures were drawn.
        #[serde(rename = "script_changed")]
        pub must_retime: bool,
        /// Whether the voice was recorded again while an agent was drawing.
        #[serde(rename = "retried")]
        pub was_recorded_again: bool,

        /// The background music. `None`: not decided. Without a code the app writes it.
        pub music: Option<MusicChoice>,
        /// The song of the project.
        pub project_music: Option<String>,
        /// The music the app writes.
        pub score: Option<Score>,
        /// Effects in the page, for the interface.
        pub sound_effects: Vec<Value>,
        /// What the mix was made from.
        pub sound_code: Option<String>,

        /// Whether where it happens matters.
        pub about_place: bool,
        /// Whether the user asked for the globe.
        pub globe_asked: bool,
        /// Whether satellite pictures were tried.
        pub satellite_tried: bool,
        /// Why there are none.
        pub satellite_error: Option<String>,
        /// Places found on the map.
        pub places: Vec<Value>,

        /// What the check still found wrong.
        pub remaining_issues: Vec<String>,
        /// Whether the scenes moved, so that locked ones could not be compared.
        #[serde(rename = "offset")]
        pub scenes_moved: bool,
        /// A change that waits for the user's yes.
        pub review: Option<Review>,
        /// Whether there are edits the pictures of the scenes do not show yet.
        pub new_edits: bool,
        /// The finished file.
        pub mp4: Option<ExportedFile>,
        /// Whether the user asked for the export.
        #[serde(rename = "export_changed")]
        pub wants_export: bool,
        /// Where to save the file once it is exported.
        pub save_to: Option<String>,
        /// The folder for other video editors.
        pub package: Option<Package>,

        /// The conversation of the drawing agent.
        #[serde(rename = "session_id")]
        pub session: Option<String>,
        /// Files got other names since that conversation began, and its agent was not told yet.
        pub renamed: bool,
        /// The agent that conversation belongs to.
        pub session_agent: Option<String>,
        /// What that conversation cost, in US dollars.
        pub session_price: f64,
        /// US dollars spent with an API key.
        pub cost: f64,
        /// US dollars Claude says this would have cost.
        pub price: f64,
        /// Tokens used.
        #[serde(rename = "token")]
        pub tokens: u64,
        /// Names of the templates the video started with.
        pub first_templates: Vec<String>,
        /// What the changes of this video could teach.
        pub lesson: Option<Lesson>,
        /// The template that learned from this video.
        pub learned_template: Option<String>,
    }
}

lenient! {
    /// A page the narration rests on.
    pub struct SourceLink {
        /// Its address.
        pub url: String,
        /// Its title.
        pub title: String,
    }
}

lenient! {
    /// A sentence the sources do not support.
    pub struct Doubt {
        /// The sentence.
        pub sentence: String,
        /// What is wrong with it.
        pub reason: String,
    }
}

lenient! {
    /// The user's choice of music.
    pub struct MusicChoice {
        /// A song of the library.
        pub code: Option<String>,
        /// Second of the song to land the main moment on.
        pub drop_at: Option<f64>,
    }
}

lenient! {
    /// Music the app writes.
    pub struct Score {
        /// Another seed is another piece.
        pub seed: u64,
        /// Its mood.
        pub mood: Option<String>,
    }
}

lenient! {
    /// A change of the pictures, scene by scene.
    pub struct Review {
        /// Scenes that look different.
        pub changed: Vec<usize>,
        /// Those among them the user did not point at.
        pub outside: Vec<usize>,
        /// Scenes the user pointed at.
        pub only: Vec<usize>,
        /// How many older versions there were before the change.
        pub before: usize,
        /// The scenes before the change.
        pub scenes: Vec<Locked>,
        /// The revision the same change left the timeline at, if it changed that too.
        pub timeline: Option<u64>,
        /// The video before the change, when its scenes were cut by then or are now.
        pub arranged: Option<Arranged>,
    }
}

lenient! {
    /// What is needed to show a timeline as it was.
    pub struct Arranged {
        /// The timeline.
        pub timeline: Timeline,
        /// The scenes it was made of, with pictures in `web/clips`, where new photos leave them alone.
        pub scenes: Vec<Scene>,
    }
}

lenient! {
    /// The exported video.
    pub struct ExportedFile {
        /// The version of the picture it shows.
        pub version: u64,
        /// Size in MB.
        pub mb: f64,
        /// Moments that stand still or are black.
        pub warnings: Vec<String>,
    }
}

lenient! {
    /// The folder for other video editors.
    pub struct Package {
        /// `running`, `done`, `failed` or empty.
        pub st: String,
        /// The version of the picture it holds.
        pub version: u64,
        /// What happens right now, or why it failed.
        pub jobs: String,
        /// Its name in the video's folder.
        pub folder: Option<String>,
    }
}

lenient! {
    /// What the changes of a video could teach.
    pub struct Lesson {
        /// `running`, `ready`, `kept`, `nothing`, `failed` or empty.
        pub st: String,
        /// Messages up to this time were looked at. Seconds since 1970.
        pub upto: f64,
        /// Version of the picture that was looked at.
        pub version: Option<u64>,
        /// Names the edits by hand that were looked at.
        pub manual: String,
        /// The three above, for what is being looked at now.
        pub now: Option<f64>,
        /// See `now`.
        pub version_now: Option<u64>,
        /// See `now`.
        pub manual_now: Option<String>,
        /// What could be kept.
        pub lines: Vec<LessonLine>,
        /// What was kept, to undo it.
        pub kept: Option<Kept>,
    }
}

lenient! {
    /// Something worth keeping.
    pub struct LessonLine {
        /// Its id.
        pub id: String,
        /// The sentence.
        pub text: String,
        /// `template`, `project`, `all` or `video`.
        #[serde(rename = "where")]
        pub place: String,
        /// `look` or `story`.
        pub part: String,
    }
}

lenient! {
    /// What a lesson changed.
    pub struct Kept {
        /// Place and id of each new rule. The place is a project or `*`.
        pub rules: Vec<(String, String)>,
        /// The template that got lines.
        pub template: Option<KeptTemplate>,
    }
}

lenient! {
    /// A template that learned something.
    pub struct KeptTemplate {
        /// Its slug.
        pub slug: String,
        /// Its name.
        pub name: String,
        /// Whether it is a new copy of a built-in one.
        pub copied: bool,
        /// File with the text it had before.
        pub before: Option<String>,
    }
}

lenient! {
    /// The video a part was cut from.
    pub struct Origin {
        /// Its address.
        pub url: String,
        /// Its title.
        pub name: String,
        /// Who published it.
        pub channel: String,
        /// Language spoken in it.
        pub language: Option<String>,
        /// Whether anybody may use it when they name the source.
        #[serde(rename = "cc")]
        pub is_free: bool,
        /// Length in seconds.
        pub duration: f64,
    }
}

lenient! {
    /// A part that was downloaded, in seconds of the original.
    pub struct Part {
        /// Start.
        pub a: f64,
        /// End.
        pub b: f64,
        /// Second of the original where the file starts.
        pub offset: f64,
    }
}

/// How far the app goes by itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Up to the finished file.
    Auto,
    /// Stops before the export, and when the agent has a question.
    #[default]
    #[serde(other)]
    Together,
}

lenient! {
    /// A sentence and when it is spoken.
    pub struct Sentence {
        /// Its words.
        pub text: String,
        /// First second.
        pub start: f64,
        /// Last second.
        pub end: f64,
        /// When each word starts.
        pub words: Vec<f64>,
    }
}

lenient! {
    sparse
    /// The style a video follows. See [`Snapshot`].
    pub struct VideoStyle {
        /// Project name.
        pub name: String,
        /// Who the video talks to.
        pub who: String,
        /// The project's own lines.
        pub rules: Vec<String>,
        /// Lines shared by every project.
        pub shared: Vec<String>,
        /// Key of the lines an agent already read.
        pub read: Option<String>,
        /// Whether the user set the voice by hand.
        pub voice_set: bool,
    }
}

impl VideoStyle {
    /// The part that came from the library.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            name: self.name.clone(),
            who: self.who.clone(),
            rules: self.rules.clone(),
            shared: self.shared.clone(),
        }
    }
}

lenient! {
    sparse
    /// One message in the conversation.
    pub struct Message {
        /// What it says.
        pub text: String,
        /// Whether the user wrote it.
        #[serde(rename = "me")]
        pub from_user: Truthy,
        /// Remarks pinned to a moment or a place.
        pub notes: Vec<Note>,
        /// Templates named in it.
        pub templates: Vec<ChosenTemplate>,
        /// Pictures sent with it.
        pub pictures: Vec<Picture>,
        /// Videos named with `@`.
        pub mentions: Vec<Mention>,
        /// Names of the documents sent with it.
        pub files: Vec<String>,
        /// Seconds since 1970.
        #[serde(rename = "t")]
        pub at: f64,
        /// Language of the conversation when it was sent.
        pub lang: Option<Language>,
        /// Whether the app or an agent wrote it.
        #[serde(rename = "ai")]
        pub from_agent: Truthy,
        /// Which agent.
        pub agent: Option<String>,
        /// Whether nobody read it yet.
        #[serde(rename = "waiting")]
        pub is_unread: Truthy,
        /// Whether it asks the user something.
        #[serde(rename = "ask")]
        pub is_question: Truthy,
        /// Answers to click.
        pub choices: Vec<Reply>,
        /// The work done before it was said.
        pub work: Option<Work>,
        /// A taste to remember for later videos.
        pub remember: Option<Taste>,
    }
}

lenient! {
    /// A lasting taste seen in a message.
    pub struct Taste {
        /// The taste, in one sentence.
        #[serde(rename = "t")]
        pub text: String,
        /// `ask` or `done`.
        pub st: String,
        /// Where it is kept: `*` for every project, else a project.
        #[serde(rename = "waiting")]
        pub place: Option<String>,
        /// The saved line.
        #[serde(rename = "animate")]
        pub line: Option<String>,
    }
}

impl Message {
    /// A message that is only words. Several of them can be read as one.
    pub fn is_only_words(&self) -> bool {
        let bare = Self {
            text: String::new(),
            at: 0.0,
            lang: None,
            from_user: Truthy(false),
            is_unread: Truthy(false),
            ..self.clone()
        };
        bare == Self::default()
    }
}

/// A switch that older code stored as `1` or `true`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Truthy(pub bool);

impl<'de> Deserialize<'de> for Truthy {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        Ok(Self(match Value::deserialize(input)? {
            Value::Bool(yes) => yes,
            Value::Number(n) => n.as_f64() != Some(0.0),
            Value::String(text) => !text.is_empty(),
            Value::Null => false,
            Value::Array(list) => !list.is_empty(),
            Value::Object(map) => !map.is_empty(),
        }))
    }
}

impl Serialize for Truthy {
    fn serialize<S: Serializer>(&self, out: S) -> Result<S::Ok, S::Error> {
        u8::from(self.0).serialize(out)
    }
}

lenient! {
    /// A remark about a moment, a point or an area of the picture.
    pub struct Note {
        /// First second.
        pub a: f64,
        /// Last second.
        pub b: Option<f64>,
        /// Centre from the left, in px.
        pub x: Option<i64>,
        /// Centre from the top, in px.
        pub y: Option<i64>,
        /// Width, in px.
        pub w: Option<i64>,
        /// Height, in px.
        pub h: Option<i64>,
        /// The element it points at.
        pub item: Option<String>,
        /// What the user said.
        pub text: String,
    }
}

lenient! {
    /// A scene of the finished page.
    pub struct Scene {
        /// Its label.
        pub name: String,
        /// First second.
        pub a: f64,
        /// Last second.
        pub b: f64,
        /// File name of its picture.
        pub picture: String,
    }
}

impl Scene {
    /// Where it is, without its picture.
    pub fn mark(&self) -> Locked {
        Locked { name: self.name.clone(), a: self.a, b: self.b, ..Locked::default() }
    }
}

impl Locked {
    /// Whether both mean the same scene.
    pub fn is_same(&self, other: &Self) -> bool {
        self.name == other.name && (self.a - other.a).abs() < 0.06
    }
}

lenient! {
    /// The name and the time of a scene.
    pub struct Locked {
        /// Its label.
        pub name: String,
        /// First second.
        pub a: f64,
        /// Last second.
        pub b: f64,
    }
}

/// An older video named with `@`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mention {
    /// Its id.
    pub id: String,
    /// Its title when it was mentioned.
    #[serde(default)]
    pub name: String,
}

/// A document the user attached.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    /// File name.
    #[serde(default)]
    pub name: String,
    /// Its text.
    #[serde(default, rename = "wording")]
    pub text: String,
}

lenient! {
    /// A picture the user gave.
    pub struct Picture {
        /// Path inside the page's folder.
        #[serde(rename = "f")]
        pub file: String,
        /// Width in px.
        pub w: i64,
        /// Height in px.
        pub h: i64,
        /// Original file name.
        pub name: String,
    }
}

lenient! {
    /// What a cut video shows on top of the footage.
    pub struct CutNarration {
        /// Its parts.
        pub scenes: Vec<CutScene>,
        /// Lines that stay on a board at the end.
        pub stuck: Vec<Value>,
        /// Whether captions are on.
        pub show_captions: bool,
        /// Words that pop up large.
        pub key_words: Vec<String>,
        /// Key words the user retyped.
        pub key_shown: BTreeMap<String, String>,
    }
}

lenient! {
    /// One part of a cut video.
    pub struct CutScene {
        /// Its label.
        pub name: String,
        /// Its title on screen.
        pub subheading: String,
        /// Its number on screen, 0 for none.
        pub number: i64,
        /// The sentences in it.
        pub sentence: Vec<Value>,
    }
}

/// The template that keeps words clear of the buttons of TikTok, Reels and Shorts.
const SAFE_ZONE: &str = "safezone";

impl Video {
    /// The video as it is saved and shown. Older versions of the app and the windows count on these fields, so
    /// they are there even when they are empty.
    pub fn to_json(&self) -> serde_json::Result<serde_json::Value> {
        let mut all = serde_json::json!({
            "id": self.id, "idea": self.idea, "idea_shown": self.idea_shown, "name": self.name, "mode": self.mode,
            "created": self.created, "duration": self.duration, "steps": self.steps, "current": self.current,
            "waiting": self.waiting, "editing": self.editing, "error": self.error, "messages": self.messages,
            "script": self.script, "templates": self.templates, "first_templates": self.first_templates,
            "use_3d": self.use_3d, "recorded": self.recorded,
        });
        if let (Some(all), serde_json::Value::Object(set)) = (all.as_object_mut(), serde_json::to_value(self)?) {
            all.extend(set);
        }
        Ok(all)
    }

    /// Its frame shape. Older videos have none and are vertical.
    pub fn frame(&self) -> Frame {
        self.aspect.as_deref().and_then(Frame::from_code).unwrap_or(Frame::VERTICAL)
    }

    /// The language spoken in it. Older videos have none and are Vietnamese.
    pub fn language(&self) -> Language {
        if self.language.as_deref() == Some("en") { Language::English } else { Language::Vietnamese }
    }

    /// The language to talk to the user in: their latest message decides, then earlier ones, then
    /// the idea. The app's own language only breaks a tie.
    pub fn talk_language(&self, app: Language) -> Language {
        let messages = self.messages.iter().rev().filter(|m| m.from_user.0).map(|m| m.text.as_str());
        messages.chain([self.shown_idea()]).find_map(Language::detect).unwrap_or(app)
    }

    /// The request as typed, when it is known.
    pub fn shown_idea(&self) -> &str {
        if self.idea_shown.is_empty() { &self.idea } else { &self.idea_shown }
    }

    /// Whether something is being done to it.
    pub fn is_at_work(&self) -> bool {
        self.current.is_some() || self.editing.is_some()
    }

    /// Whether it was drawn and checked, and nothing is being done to it.
    pub fn is_finished(&self) -> bool {
        self.steps.is_done(StepName::Check) && !self.scenes.is_empty() && self.review.is_none() && !self.is_at_work()
    }

    /// Whether this scene must stay as it is.
    pub fn is_locked(&self, scene: &Locked) -> bool {
        self.locked.iter().any(|locked| locked.is_same(scene))
    }

    /// Whether words keep clear of the buttons of the video apps. Only when the user chose it.
    pub fn has_safe_zone(&self) -> bool {
        self.templates.iter().any(|t| t.slug == SAFE_ZONE)
    }
}
