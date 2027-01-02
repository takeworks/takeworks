//! The sound of a video: its voice track, its music, its effects, and the mix.
//!
//! Everything here reads and writes files in the folder of one video. The names of those files are
//! the ones the app has always used, so old videos can be mixed again. Work is plain and blocking:
//! call it where waiting is fine, and end it early with [`Stop`].

mod arrange;
mod beat;
mod clear_voice;
mod drone;
mod effects;
mod error;
mod even;
mod matching;
mod mix;
mod moods;
mod mostly_music;
mod own_song;
mod page;
#[cfg(test)]
mod parity;
mod program;
mod random;
mod reverb;
mod score;
mod signal;
mod song;
mod stems;
mod voice;
mod wav;

pub use arrange::{Arrangement, Bleep, HEADER, PICTURE, Part, WavFile};
pub use clear_voice::{Strength as VoiceStrength, clear_voice};
pub use effects::{Catalogue, Effect, PageSounds, Sound};
pub use error::Error;
pub use mix::{Mix, mix};
pub use mostly_music::is_mostly_music;
pub use page::{Loudness, PageParts, split_page, stepping_back};
pub use score::{ComposedTrack, compose_track};
pub use song::{SongBeat, convert, measure};
pub use stems::{Stem, split_mix};
pub use takeworks_programs::Stop;
pub use voice::{Voice, build_voice};
pub use wav::Wav;

pub(crate) type Result<T, E = Error> = std::result::Result<T, E>;

/// Sound files of a video have this many samples a second.
pub(crate) const RATE: f64 = 48_000.0;
