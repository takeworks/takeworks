use std::io;

/// Why sound could not be made.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Not a song, or a very short one.
    #[error("This song could not be read, or it is shorter than 20 seconds")]
    UnreadableSong,
    /// Nothing to place cuts on.
    #[error("This song has no bass drum clear enough to cut to")]
    NoClearBeat,
    /// The recorded voice belongs to another script.
    #[error("The script changed after it was read aloud. Make the voice again")]
    ScriptChanged,
    /// The app does not read long dashes aloud.
    #[error("Sentence {0} has a long dash. Replace it, the voice cannot read it")]
    LongDash(usize),
    /// A recorded sentence has no sound in it.
    #[error("Sentence {0} was recorded without any sound. Make the voice again")]
    SilentTake(usize),
    /// `ffmpeg` failed, or the work was called off.
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    /// A file of the video does not hold what it should.
    #[error("{file}: {reason}")]
    BadFile {
        /// Its name.
        file: String,
        /// What is wrong.
        reason: String,
    },
    /// A file could not be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl Error {
    /// Whether the message helps the user. The others belong in the log.
    pub fn is_for_user(&self) -> bool {
        !matches!(self, Self::Program(_) | Self::BadFile { .. } | Self::Io(_))
    }

    pub(crate) fn bad_file(file: impl AsRef<std::path::Path>, reason: impl ToString) -> Self {
        let file = file.as_ref().file_name().unwrap_or_default().to_string_lossy().into_owned();
        Self::BadFile { file, reason: reason.to_string() }
    }
}
