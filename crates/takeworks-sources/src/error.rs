//! Errors returned by this crate. The messages are written for the person using the app.

use std::io;

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("This address cannot be opened")]
    ForbiddenAddress,
    #[error("The page did not answer: {0}")]
    Unanswered(String),
    #[error("The page is not text")]
    NotText,
    #[error("Could not read {0}. The page blocks reading programs or needs a login. Paste the text you need here")]
    UnreadablePage(String),

    #[error("The video reader could not be fetched. Check the connection, then try again")]
    ReaderNotFetched(#[source] Cause),
    #[error("The video reader that arrived is not the published one, so it was thrown away. Try again later")]
    ReaderNotGenuine,
    #[error("The video reader does not work on this computer")]
    ReaderBroken(#[source] Cause),

    #[error("{site} does not let this video be read: it is private or blocked, or the network is down")]
    VideoRefused { site: &'static str },
    #[error(
        "YouTube wants proof that this network is not a bot. Try again later, or download the video and drag the file here"
    )]
    AskedForProof,
    #[error("{0} does not let this video be read without a login. Download the video, then drag the file here")]
    LoginNeeded(&'static str),
    #[error("This link is not a single video. Paste the link of exactly one video")]
    NotOneVideo,
    #[error("YouTube refuses to give this part right now. Wait a little, then press Try again")]
    PartRefused,
    #[error("The words of this YouTube video could not be read: it is private or blocked, or has no captions")]
    NoCaptions,
    #[error("YouTube does not give the captions of this video yet, try again in a few minutes")]
    CaptionsRefused,
    #[error("YouTube does not answer, try again later")]
    YouTubeSilent,
    #[error("This YouTube video has almost no speech to work from")]
    NoSpeech,

    /// Something the user cannot do anything about.
    #[error("{0}")]
    Internal(Cause),
}

/// What went wrong underneath.
pub type Cause = Box<dyn std::error::Error + Send + Sync>;

impl Error {
    pub(crate) fn internal(cause: impl Into<Cause>) -> Self {
        Self::Internal(cause.into())
    }

    /// Whether the message helps the user. The others belong in the log.
    pub fn is_for_user(&self) -> bool {
        !matches!(self, Self::Internal(_))
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::internal(e)
    }
}

/// Addresses can hold signatures and tokens, so they stay out of messages and logs.
impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        Self::Unanswered(plain(e))
    }
}

pub(crate) fn plain(e: reqwest::Error) -> String {
    let e = e.without_url();
    if e.is_timeout() { "it took too long".into() } else { e.to_string() }
}
