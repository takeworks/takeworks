use takeworks_agent::turn::TurnError;

/// Work the user stopped. It is no mistake, so it is never shown.
pub(crate) const STOPPED: &str = "Stopped";

/// Why something could not be made.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("This file has no audio or can't be read: {0}")]
    NoVoice(String),
    #[error("Couldn't transcribe this part: {0}")]
    PartNotHeard(String),
    #[error("Couldn't join the picture: {0}")]
    NoJoin(String),
    #[error("Couldn't join the sound: {0}")]
    NoJoinedSound(String),
    #[error("Transcription failed: {0}")]
    NotHeard(String),
    #[error("The agent didn't pick parts that can be used. {0}")]
    NoParts(String),
    #[error("Another skill is still being made. Try again when it’s done")]
    Busy,
    #[error("Paste a link to one YouTube video, TikTok or Instagram Reel")]
    NotALink,
    #[error("Export this video as MP4 first, then the app can learn from it")]
    NotExported,
    #[error("You can save a skill once the video is finished")]
    NotFinished,
    #[error("Demo frames can only be drawn for your own skills")]
    NotYourTemplate,
    #[error("This skill has no pictures for the agent to look at")]
    NothingToLookAt,
    #[error("The agent couldn’t write the skill after three tries. Try again")]
    NoTemplate,
    #[error("The agent couldn’t rewrite it. Try again")]
    NoReview,
    #[error("The agent couldn’t draw the demo frames. Try again")]
    NoDemo,
    #[error(
        "The program that captures frames is missing. Install TakeWorks again, or check that antivirus did not remove it"
    )]
    NoCamera,
    /// Something the user cannot do right now. The words say why.
    #[error("{0}")]
    Refused(&'static str),
    #[error("The agent is working. Create it when it's done")]
    AgentAtWork,
    #[error("Export the MP4 first")]
    ExportFirst,
    #[error("Already being created")]
    PackageRunning,
    #[error("No sources found")]
    NoSources,
    #[error("The script came back without a title line. Try again")]
    NoTitleLine,
    #[error("The script came back incomplete. Try again")]
    ShortNarration,
    #[error("The number of lines doesn't match the recording")]
    OtherSentences,
    #[error("The script is empty")]
    EmptyScript,
    #[error("The fact checker did not answer after three tries: {0}")]
    NoCheck(String),
    #[error("This voice needs an ElevenLabs key. Add it in Settings, then press Retry this step")]
    NoVoiceKey,
    #[error("{0} hasn't drawn anything yet")]
    NothingDrawn(&'static str),
    #[error("Could not capture the frame: {0}")]
    NoPhotos(String),
    #[error("Could not capture frames to compare: {0}")]
    NoComparison(String),
    #[error("The page has an error: {0}")]
    BrokenPage(String),
    #[error("Couldn't extract the frames: {0}")]
    NoFrames(String),
    #[error("Could not export: {0}")]
    NotRecorded(String),
    /// A step failed. The words are for the user.
    #[error("{0}")]
    Step(String),
    #[error("There is not enough free space. This file needs about {} MB, and {} MB are free", .needed / 1_000_000, .free / 1_000_000)]
    NoSpace { needed: u64, free: u64 },
    #[error(transparent)]
    Timeline(#[from] takeworks_timeline::Refused),
    #[error(transparent)]
    Narration(#[from] takeworks_narration::Error),
    #[error(transparent)]
    Sound(#[from] takeworks_sound::Error),
    #[error(transparent)]
    Edits(#[from] takeworks_page::edits::BadEdits),
    #[error(transparent)]
    Clips(#[from] takeworks_clips::Error),
    #[error(transparent)]
    Cutout(#[from] takeworks_cutout::Error),
    #[error(transparent)]
    Agent(#[from] TurnError),
    #[error(transparent)]
    Library(#[from] takeworks_library::Error),
    #[error(transparent)]
    Text(#[from] takeworks_text::Error),
    #[error(transparent)]
    Media(#[from] takeworks_media::Error),
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    #[error(transparent)]
    Settings(#[from] takeworks_settings::Error),
    #[error(transparent)]
    Sources(#[from] takeworks_sources::Error),
    #[error(transparent)]
    Video(#[from] takeworks_video::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl Error {
    /// Whether the message helps the user. The others belong in the log.
    pub fn is_for_user(&self) -> bool {
        match self {
            Self::Io(_) | Self::Program(_) | Self::Agent(TurnError::Io(_)) => false,
            Self::Cutout(e) => !matches!(e, takeworks_cutout::Error::Io(_) | takeworks_cutout::Error::Program(_)),
            Self::Library(e) => !matches!(e, takeworks_library::Error::Io(_) | takeworks_library::Error::Damaged(_)),
            Self::Media(e) => e.is_for_user(),
            Self::Sources(e) => e.is_for_user(),
            Self::Sound(e) => e.is_for_user(),
            Self::Narration(e) => e.is_for_user(),
            _ => true,
        }
    }

    /// Whether only the user can clear it up. Anything else can simply be tried again.
    pub(crate) fn needs_user(&self) -> bool {
        use takeworks_clips::Error::TooFewWords;
        matches!(
            self,
            Self::Step(_)
                | Self::Refused(_)
                | Self::NoParts(_)
                | Self::NoVoiceKey
                | Self::EmptyScript
                | Self::OtherSentences
                | Self::NoVoice(_)
                | Self::NoSpace { .. }
                | Self::Clips(TooFewWords)
                | Self::Agent(TurnError::BudgetReached { .. })
        )
    }

    /// What the user reads about it.
    pub fn told(&self) -> String {
        if self.is_for_user() {
            self.to_string()
        } else {
            "The app hit an unexpected error in this step. Your current version is safe. Press Retry".to_owned()
        }
    }
}
