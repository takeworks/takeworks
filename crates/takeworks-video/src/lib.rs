//! One video: its file on disk, its frame, language, length and title, and where the MP4 goes.
//!
//! Nothing here starts a program, asks an agent or knows about HTTP.

mod choices;
mod clip;
pub mod diagnostics;
mod edit;
mod error;
mod export;
mod frame;
pub mod json;
mod language;
mod length;
mod numbers;
mod old_names;
mod progress;
pub mod report;
mod request;
mod sentences;
mod space;
mod store;
mod timeline;
mod title;
mod used_footage;
mod video;

pub use choices::{Reply, replies};
pub use clip::Clip;
pub use edit::{Edit, EditStyle, PartColour};
pub use error::Error;
pub use export::{check_target, file_to_open, remove_partial_copies, save_copy};
pub use frame::Frame;
pub use language::Language;
pub use length::requested_seconds;
pub use numbers::spoken_numbers;
pub use progress::{Job, Step, StepName, StepState, Steps, Waiting, Work};
pub use request::{Request, ToolCall};
pub use sentences::split_sentences;
pub use space::folder_bytes;
pub use store::{NAMES, Videos};
pub use timeline::StoredTimeline;
pub use title::{cut_title, first_title, new_id, unique_title};
pub use used_footage::{FootageReport, SeenFile, UnusedFile, UsedFile, UsedFolder};
pub use video::{
    Arranged, CutNarration, CutScene, Document, Doubt, ExportedFile, Kept, KeptTemplate, Lesson, LessonLine, Locked,
    Mention, Message, Mode, MusicChoice, Note, Origin, Package, Part, Picture, Review, Scene, Score, Sentence,
    SourceLink, Taste, Truthy, Video, VideoStyle,
};

/// Result of a call in this crate.
pub type Result<T> = std::result::Result<T, Error>;
