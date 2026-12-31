//! What is said in a recording, and when.
//!
//! [`Recognizer`] listens with models that the user installs from the app: small ones that run inside the app, and a
//! large one for `whisper-cli`. It blocks; a [`Stop`] calls it off.

mod large;
mod recognizer;
mod small;

pub use recognizer::{Heard, Phrase, Recognizer};
pub use takeworks_programs::{Error, Stop};
