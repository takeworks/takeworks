//! Turns the best parts of a long video of somebody talking into vertical videos of 1080x1920.
//!
//! 1. [`words`] puts together what was heard, [`Scene::read`] what was seen.
//! 2. An agent answers [`question`], and [`read_plans`] checks its answer: which parts, and what to show with each.
//! 3. [`Clip`] takes one part and leaves out its long silences. [`Film`] draws it in a [`Style`] and writes the file.
//!
//! The speech and the voice stay as they are. Nothing here asks an agent or listens by itself.

mod canvas;
mod clip;
mod film;
mod plan;
mod scene;
mod styles;
mod text;

pub use clip::Clip;
pub use film::{Film, Mask};
pub use plan::{ClipPlan, Item, Kind, mistakes, question, read_plans};
pub use scene::{Face, Scene, Word, words};
pub use styles::{Painter, Picture, Style};
pub use text::Fonts;

/// Width of a vertical video.
pub const WIDTH: u32 = 1080;
/// Height of a vertical video.
pub const HEIGHT: u32 = 1920;
/// Pictures a second.
pub const FPS: u32 = 30;

/// Why no video came out.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("There is not enough speech in this video")]
    TooFewWords,
    #[error("This part has no picture that can be read")]
    NoPicture,
    #[error("A font cannot be read: {0}")]
    BadFont(String),
    #[error("The picture has {picture} seconds and the sound {sound}")]
    Uneven { picture: f64, sound: f64 },
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

type Result<T, E = Error> = std::result::Result<T, E>;
