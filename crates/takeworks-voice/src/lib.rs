//! The free voices that run on this computer: Kokoro reads English, VieNeu reads Vietnamese.
//!
//! They run in a small program of their own, `takeworks-voice`: a model takes about a gigabyte of memory, which is free again as
//! soon as the program ends, and stopping a recording is stopping the program.

mod english;
mod error;
mod files;
mod model;
mod numbers;
mod sound;
mod vietnamese;

pub use english::{Accent, English, Lexicon, Reader, Tagged, sounds};
pub use error::{Error, Result};
pub use sound::Sound;
pub use vietnamese::{Choice, Read, Vietnamese};
