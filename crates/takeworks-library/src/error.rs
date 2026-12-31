//! Errors returned by this crate. The messages are written for the person using the app.

/// Why a library call failed.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("This project does not exist")]
    NoSuchProject,
    #[error("A project needs a name")]
    ProjectNeedsName,
    #[error("There is already a project with this name, pick another one")]
    ProjectNameTaken,
    #[error("At most {0} lines, remove some old ones")]
    TooManyRules(usize),
    #[error("This skill is no longer in the library")]
    NoSuchTemplate,
    #[error("A skill needs a name")]
    TemplateNeedsName,
    #[error("There is already a skill with this name, pick another one")]
    TemplateNameTaken,
    #[error("This folder is not a skill. It needs a SKILL.md with a name and at least one part")]
    NotASkill,
    #[error("Write at least one part: story, style, captions or rule")]
    EmptyTemplate,
    #[error("Pick at least one thing to keep: style or story")]
    NothingToKeep,
    #[error("Built-in skills cannot be edited, create a new one")]
    BuiltInTemplate,
    #[error("Only your own skills can be deleted")]
    NotYourTemplate,
    #[error("This skill is too long. Shorten its text in Skills, then save again")]
    TemplateTooLong,
    #[error("This song is no longer in the library")]
    NoSuchTrack,
    #[error("This spot is too close to the start or the end of the song")]
    DropTooCloseToEdge,
    #[error("This ElevenLabs account does not have that voice")]
    UnknownVoice,
    #[error("This file is gone")]
    NoSuchFootage,
    #[error("This file is in a linked folder. Rename or remove it there")]
    LinkedFootage,
    #[error("This folder could not be found")]
    NoSuchFolder,
    #[error("This folder holds too much. Choose one that only has your footage")]
    FolderTooWide,
    #[error("It is not clear where this file should go")]
    BadScope,
    #[error("The app cannot read this kind of file yet")]
    UnsupportedFile,
    #[error("The file is empty or larger than 8 GB")]
    BadFileSize,
    #[error("This file could not be opened, it may be damaged")]
    UnreadableFile,
    #[error("This file is already there")]
    AlreadyThere,
    #[error("A file needs a name")]
    FootageNeedsName,
    #[error("There is already a file with this name there, rename it first")]
    FootageNameTaken,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("A library file is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}
