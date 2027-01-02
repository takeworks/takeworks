//! Records what a video says.
//!
//! [`Narrator`] reads every sentence, with a voice of this computer or one of ElevenLabs, listens to what it made and
//! keeps the clearest take. [`Packs`] are the voices and the model for hearing that the user installs from the app.

mod download;
mod eleven;
mod error;
mod install;
mod packs;
mod score;
mod takes;
mod voices;
mod work;

pub use eleven::{ElevenLabs, Spoken};
pub use error::{Error, Result};
pub use install::{Installer, Progress, State};
pub use packs::{Installed, Item, Packs};
pub use takes::{Narrator, ReadBy, Reading};
pub use voices::{Engine, LocalVoice, Voice, about_in_english, free_voices};
