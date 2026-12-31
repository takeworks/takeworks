//! Public input and output types.

use serde::{Deserialize, Serialize};

/// The part of a file to analyze, in seconds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Clip {
    /// Where to start reading.
    pub start: f64,
    /// Where to stop. `None` reads up to ten minutes.
    pub end: Option<f64>,
}

/// Everything measured in a song. All times are seconds from the start of the file.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BeatMap {
    /// Beats per minute. Fast songs may be reported at half speed.
    pub bpm: f64,
    /// Whether the tempo holds. When false, `beats` and `bars` are empty: use `accents` only.
    pub steady: bool,
    /// How well the grid fits the hits, from 0 to 1.
    pub confidence: f64,
    /// How sure it is that beats are not half a beat off, from 0 to 1.
    pub phase_confidence: f64,
    /// How sure it is which beat starts each bar, from 0 to 1. Treat below 0.5 as a guess.
    pub bar_confidence: f64,
    /// Time of every beat.
    pub beats: Vec<f64>,
    /// Time of the first beat of every four-beat bar.
    pub bars: Vec<f64>,
    /// Strong hits. The best places to cut.
    pub accents: Vec<Accent>,
    /// Quiet and loud parts, in order, covering the whole clip.
    pub sections: Vec<Section>,
    /// Where a quiet part turns loud.
    pub drops: Vec<f64>,
}

/// One strong hit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Accent {
    /// When it happens.
    pub time: f64,
    /// How strong it is, from 0 to 1.
    pub strength: f64,
}

/// A stretch of the song with about the same energy.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Section {
    /// Where it starts.
    pub start: f64,
    /// Where it ends.
    pub end: f64,
    /// How loud it is compared with the rest of the song.
    pub kind: SectionKind,
}

/// How loud a [`Section`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SectionKind {
    /// Little or no bass: intro, breakdown, outro.
    Quiet,
    /// Full bass.
    Loud,
}
