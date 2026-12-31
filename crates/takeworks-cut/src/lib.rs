//! Decides where to cut filmed or recorded speech, and when every word is heard afterwards.
//!
//! Nothing here starts a program: callers bring the words that were heard and the sound, and get times and samples.

mod loudness;
mod matching;
mod pieces;
mod plan;
mod recording;
mod timing;
mod word;

pub use loudness::Loudness;
pub use matching::shared;
pub use pieces::{Cut, Footage, Part, Piece, cut};
pub use plan::{Kept, Plan, check_plan};
pub use recording::{Recording, cut_recording};
pub use timing::fit_words;
pub use word::{Word, plain, settle};

/// Pictures a second.
pub const FPS: usize = 30;
/// Samples a second, in every sound this crate reads or makes.
pub const RATE: usize = 48_000;
/// Samples in one step of [`Loudness`].
const STEP: usize = RATE / 100;

/// Rounded to `digits` decimals, the way a printed number is.
fn round(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}
