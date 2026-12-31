//! Errors returned by this crate.

/// Why a song could not be analyzed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The `ffmpeg` program could not be started.
    #[error("could not run ffmpeg: {0}")]
    FfmpegMissing(#[source] std::io::Error),
    /// `ffmpeg` could not read audio from the file.
    #[error("could not read audio: {0}")]
    Decode(String),
    /// The clip range makes no sense.
    #[error("the clip must start at 0 or later and end after it starts")]
    InvalidClip,
    /// There is too little audio to find a tempo.
    #[error("need at least {min} seconds of audio, got {got:.1}")]
    TooShort {
        /// Shortest length accepted, in seconds.
        min: f64,
        /// Length received, in seconds.
        got: f64,
    },
    /// The audio has no hits at all.
    #[error("the audio is silent")]
    Silent,
}
