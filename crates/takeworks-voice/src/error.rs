//! What can go wrong while a voice reads.

use std::path::PathBuf;

/// The result of this crate's functions.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why a voice could not read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file of the voice is missing or cannot be opened.
    #[error("{} could not be opened: {source}", path.display())]
    File {
        /// The file.
        path: PathBuf,
        /// What the system said.
        source: std::io::Error,
    },
    /// A file of the voice does not hold what it should.
    #[error("{} is damaged: {why}", path.display())]
    Damaged {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        why: String,
    },
    /// The voice asked for is not there.
    #[error("There is no voice called {0}")]
    NoSuchVoice(String),
    /// The model stopped.
    #[error("The voice model failed: {0}")]
    Model(String),
    /// The finished sound could not be saved.
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl<T> From<ort::Error<T>> for Error {
    fn from(error: ort::Error<T>) -> Self {
        Self::Model(error.to_string())
    }
}
