//! Finds the tempo, beats, accents and drops of a song so video cuts can land on them.
//!
//! ```no_run
//! use takeworks_beat::{Clip, analyze_file};
//!
//! let map = analyze_file("song.mp3".as_ref(), Clip { start: 0.0, end: Some(60.0) })?;
//! for accent in map.accents.iter().filter(|a| a.strength > 0.5) {
//!     println!("cut at {:.3}s", accent.time);
//! }
//! # Ok::<(), takeworks_beat::Error>(())
//! ```
//!
//! Prefer [`BeatMap::accents`] for cuts: they are measured hits. [`BeatMap::beats`] is a
//! fitted grid, which can sit half a beat off when [`BeatMap::phase_confidence`] is low.

mod accents;
mod analysis;
mod bars;
mod decode;
mod error;
mod grid;
mod onset;
mod sections;
mod stats;
mod tempo;
mod types;

pub use analysis::{analyze_file, analyze_samples};
pub use decode::SAMPLE_RATE;
pub use error::Error;
pub use types::{Accent, BeatMap, Clip, Section, SectionKind};
