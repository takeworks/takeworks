/// Result of a call into this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Why nothing was recorded or installed.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error(
        "This computer doesn’t have an English voice yet. Open Settings, install English voice, then retry this step"
    )]
    NoEnglishVoice,
    #[error(
        "This computer doesn’t have a Vietnamese voice yet. Open Settings, install Vietnamese voice, then retry this step"
    )]
    NoVietnameseVoice,
    #[error("This computer can’t check the speech yet. Open Settings, install the speech check, then retry this step")]
    NotHearing,
    #[error("This voice can't be used: {0}")]
    BadVoice(String),
    #[error("The voice stopped: {0}")]
    VoiceFailed(String),
    #[error("The voice took too long. Close other apps, then retry this step")]
    VoiceTooSlow,

    #[error("That doesn't look like a full key. Copy the whole key again")]
    BadKey,
    #[error("ElevenLabs rejected this key")]
    KeyRejected,
    #[error("This key can't list voices. Open the ElevenLabs API key page and allow read access to Voices")]
    KeyWithoutVoices,
    #[error("ElevenLabs has a problem ({0}). Try again later")]
    ElevenLabsBroken(u16),
    #[error("Could not reach ElevenLabs. Check your connection and try again")]
    ElevenLabsAway,
    #[error("ElevenLabs error {0}: {1}")]
    ElevenLabsRefused(u16, String),

    #[error("You need at least {0} GB of free disk space")]
    NoSpace(u64),
    #[error("The download server refused ({0}). Try again later")]
    DownloadRefused(u16),
    #[error("Connection lost. Install again to pick up where it stopped")]
    ConnectionLost,
    #[error("The download was damaged and has been removed. Install again")]
    DownloadDamaged,
    #[error("The disk is full")]
    DiskFull,
    #[error("The voice test made no sound")]
    Silent,

    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    #[error(transparent)]
    Io(std::io::Error),
}

impl Error {
    /// Whether the message helps the user. The others belong in the log.
    pub fn is_for_user(&self) -> bool {
        !matches!(self, Self::Io(_) | Self::Program(_))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::StorageFull { Self::DiskFull } else { Self::Io(e) }
    }
}
