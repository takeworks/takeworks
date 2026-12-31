//! Beat-synced montage pipeline: downloads multiple footage links, picks shots and short voice lines
//! against a song's sections and drops, and renders frame-accurate 30 fps cuts with ducked audio.

mod download;
mod pick;
mod render;
mod timing;

use serde::{Deserialize, Serialize};
use takeworks_beat::SectionKind;

/// Frames per second of every beat-synced montage.
pub(super) const BEAT_FPS: f64 = 30.0;
/// Default montage length in seconds when the user does not specify one.
pub(super) const DEFAULT_BEAT_SECONDS: f64 = 35.0;

/// One downloaded part of a footage source.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BeatPart {
    /// Index of this part inside its source.
    pub index: usize,
    /// Folder name under `build/` (for example `beat-src-0-0`).
    pub folder: String,
    /// Start in seconds of the original YouTube video.
    pub start: f64,
    /// End in seconds of the original YouTube video.
    pub end: f64,
    /// Offset in seconds where `source.mp4` begins inside the original.
    pub offset: f64,
}

/// One YouTube video downloaded for a montage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BeatSource {
    /// 0-based order as given in the request.
    pub index: usize,
    /// Original URL.
    pub url: String,
    /// Video title.
    pub title: String,
    /// Publisher / channel name, kept for credits and Footage.
    pub channel: String,
    /// Full length of the YouTube video in seconds.
    pub duration: f64,
    /// Whether Creative Commons / free to reuse with attribution.
    pub is_free: bool,
    /// Detected language code, if known.
    pub language: Option<String>,
    /// Downloaded segments of this video.
    pub parts: Vec<BeatPart>,
}

/// Normalized non-black content rectangle `[x0, y0, x1, y1]` in `0.0..=1.0` coordinates.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub(super) struct ActiveBox {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
}

impl Default for ActiveBox {
    fn default() -> Self {
        Self { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }
    }
}

/// One candidate visual shot detected locally from downloaded footage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BeatShotCandidate {
    /// 1-based global ID printed on the contact sheet.
    pub id: usize,
    /// Source index in `BeatSource`.
    pub source: usize,
    /// Part index inside `BeatSource::parts`.
    pub part: usize,
    /// Start time in seconds of the original video.
    pub start: f64,
    /// End time in seconds of the original video.
    pub end: f64,
    /// Mid-shot timestamp photographed for the contact sheet.
    pub thumb_at: f64,
    /// Detected non-black content area of the shot.
    pub active_box: ActiveBox,
    /// True when the thumbnail is almost pure black or blank.
    pub is_black: bool,
    /// True when the thumbnail looks like a flat title card or slate.
    pub is_title_card: bool,
    /// True when a large close-up face suggests a talking-head interview.
    pub is_interview: bool,
}

impl BeatShotCandidate {
    pub(super) fn usable(&self, allow_flagged: bool) -> bool {
        !self.is_black && self.duration() > 0.0 && (allow_flagged || !(self.is_title_card || self.is_interview))
    }

    /// A face or a flat background alone is too weak a reason to reject all the footage.
    pub(super) fn allow_flagged(shots: &[Self]) -> bool {
        !shots.iter().any(|shot| shot.usable(false))
    }

    /// Usable length of this shot in seconds.
    pub(super) fn duration(&self) -> f64 {
        (self.end - self.start).max(0.0)
    }
}

/// One recognized word inside a spoken phrase.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct RecognizedWord {
    pub text: String,
    /// Start in seconds of the original video.
    pub start: f64,
    /// End in seconds of the original video.
    pub end: f64,
}

/// One spoken phrase recognized from a downloaded part's audio.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BeatVoiceLine {
    /// 1-based ID shown to the agent.
    pub id: usize,
    /// Source index in `BeatSource`.
    pub source: usize,
    /// Part index inside `BeatSource::parts`.
    pub part: usize,
    /// Start time in seconds of the original video.
    pub start: f64,
    /// End time in seconds of the original video.
    pub end: f64,
    /// Full recognized phrase text.
    pub text: String,
    /// Word-level timestamps in seconds of the original video.
    pub words: Vec<RecognizedWord>,
}

/// Cached local analysis of all downloaded footage (shots + recognized voice lines + sheets).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct BeatCatalog {
    pub shots: Vec<BeatShotCandidate>,
    pub voices: Vec<BeatVoiceLine>,
    pub sheets: Vec<String>,
}

/// One musical chapter of the selected song window.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct SongChapter {
    /// 0-based chapter index.
    pub index: usize,
    /// Quiet (build-up / breakdown) or loud (drop / chorus).
    pub kind: SectionKind,
    /// Index into `SongWindow::beats` where this chapter starts (a drop beat for loud chapters).
    pub start_beat: usize,
    /// Exclusive index into `SongWindow::beats` where this chapter ends.
    pub end_beat: usize,
    /// True when this chapter opens on a musical drop.
    pub starts_on_drop: bool,
    /// Start time relative to window start, in seconds.
    pub start_sec: f64,
    /// End time relative to window start, in seconds.
    pub end_sec: f64,
    /// Suggested number of shots for this chapter at normal pace.
    pub target_shots: usize,
}

/// The analyzed song window used to time a montage.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct SongWindow {
    /// Path to the audio file on disk (relative to video folder, e.g. `music/song.m4a` or `build/beat-music.wav`).
    pub audio_rel: String,
    /// Human-readable music name for end credits.
    pub credit_name: String,
    /// True when the user provided/named this song; false when composed by the app.
    pub is_user_song: bool,
    /// Tempo in BPM.
    pub bpm: f64,
    /// Start time inside the song file, in seconds.
    pub start: f64,
    /// Beat timestamps in seconds of the song file, starting at `start`.
    pub beats: Vec<f64>,
    /// Musical chapters partitioning `0..beats.len() - 1`.
    pub chapters: Vec<SongChapter>,
}

/// Cut pacing preference chosen by the user or agent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Pace {
    Slower,
    #[default]
    Normal,
    Faster,
}

/// One shot selected by the agent inside a chapter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct ChosenShot {
    /// Candidate shot ID from `BeatCatalog::shots`.
    pub id: usize,
    /// Horizontal focus in `0.0..=1.0` (`0.5` = center).
    #[serde(default = "default_focus")]
    pub focus_x: f64,
    /// Optional offset into the candidate shot in seconds.
    #[serde(default)]
    pub offset: f64,
}

fn default_focus() -> f64 {
    0.5
}

/// One voice line selected by the agent for a chapter.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct ChosenVoice {
    /// Source index (`BeatSource::index`).
    pub source: usize,
    /// Part index (`BeatPart::index`).
    #[serde(default)]
    pub part: usize,
    /// Start in seconds of the original video.
    pub start: f64,
    /// End in seconds of the original video.
    pub end: f64,
    /// Short caption text shown on screen.
    pub text: String,
    /// Optional key word to align with a drop beat (e.g. `"zero"`).
    #[serde(default)]
    pub anchor_word: Option<String>,
    /// Optional `"drop"` | `"start"` | `"gap"` placement hint.
    #[serde(default)]
    pub anchor_at: Option<String>,
    /// Optional exact timestamp (in original video seconds) of `anchor_word`.
    #[serde(default)]
    pub anchor_time: Option<f64>,
}

/// One chapter returned by the agent.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct BeatChapter {
    pub name: String,
    pub shots: Vec<ChosenShot>,
    #[serde(default)]
    pub voices: Vec<ChosenVoice>,
}

/// The agent's creative plan (without timing — timing is computed by the app).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct BeatPlan {
    pub name: String,
    #[serde(default)]
    pub pace: Pace,
    #[serde(default = "default_true")]
    pub show_captions: bool,
    #[serde(default = "default_one")]
    pub caption_size: f64,
    pub chapters: Vec<BeatChapter>,
}

fn default_true() -> bool {
    true
}

fn default_one() -> f64 {
    1.0
}

/// A shot with exact beat-locked 30 fps frame timing computed by the app.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct TimedShot {
    pub shot_id: usize,
    pub chapter: usize,
    pub source: usize,
    pub part: usize,
    /// Start inside the original video, in seconds.
    pub trim_start: f64,
    pub focus_x: f64,
    pub active_box: ActiveBox,
    /// Start beat index in `SongWindow::beats`.
    pub start_beat: usize,
    /// Number of whole beats this shot spans.
    pub beat_span: usize,
    /// First frame index in the montage at 30 fps.
    pub start_frame: usize,
    /// Exact frame count at 30 fps.
    pub frames: usize,
    /// True when this shot opens a chapter on a musical drop.
    pub on_drop: bool,
    /// True for the very last shot (receives end hold + fade out).
    pub is_last: bool,
}

/// A voice line placed onto the montage timeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct PlacedVoice {
    pub chapter: usize,
    pub source: usize,
    pub part: usize,
    /// Start inside the original video, in seconds.
    pub src_start: f64,
    /// End inside the original video, in seconds.
    pub src_end: f64,
    /// Where this voice line begins in the montage, in seconds.
    pub at: f64,
    /// Duration of the voice clip, in seconds.
    pub duration: f64,
    /// Caption text.
    pub text: String,
    /// Word start times relative to montage start, in seconds.
    pub word_times: Vec<f64>,
}

/// Chapter span on the rendered montage timeline.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(super) struct TimedChapter {
    pub index: usize,
    pub name: String,
    pub start_sec: f64,
    pub end_sec: f64,
    pub starts_on_drop: bool,
}

/// Fully timed montage ready for rendering.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct TimedMontage {
    pub plan: BeatPlan,
    pub chapters: Vec<TimedChapter>,
    pub shots: Vec<TimedShot>,
    pub voices: Vec<PlacedVoice>,
    pub total_frames: usize,
    pub total_duration: f64,
}
