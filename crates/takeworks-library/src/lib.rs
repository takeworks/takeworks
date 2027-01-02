//! What the user keeps between videos: projects, templates, music and footage.
//!
//! Everything is a plain file in two folders: the templates that ship with the app, and the
//! user's own folder. Nothing here knows about a running video, HTTP or the UI.
//!
//! ```no_run
//! use takeworks_library::Library;
//!
//! let library = Library::new("skills", "user");
//! for template in library.templates()? {
//!     println!("#{}", template.name);
//! }
//! # Ok::<(), takeworks_library::Error>(())
//! ```

mod brand;
mod clicks;
mod colours;
mod community;
mod error;
mod fill_in;
mod footage;
mod layout;
mod lessons;
mod linked_folders;
mod music;
mod older_skills;
mod palette;
mod probe;
mod project_choices;
mod projects;
mod skill_catalog;
mod skill_folders;
mod store;
mod style;
mod style_guess;
mod taken;
mod template_from_video;
mod template_learned;
mod template_tags;
mod templates;
mod text;

use std::{
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

pub use brand::{Brand, BrandColor, BrandFile, BrandFont, BrandPicture, BrandRole, family_name};
pub use clicks::FootageClick;
pub use colours::colour_options;
pub use community::{Community, CommunityTemplate, pack_on_site};
pub use error::Error;
pub use fill_in::{ChoiceOption, Field, FieldKind, FieldSpec, validate_values};
pub use footage::{Footage, FootageEdit, FootageKind, MAX_FOOTAGE_BYTES, Mentioned, VideoRef, is_footage};
pub use layout::{is_template_picture, todays_slug};
pub use lessons::{KeptLine, TaughtTemplate};
pub use linked_folders::{FolderState, FolderView, LinkedFolder, MOST_LINKED_FILES};
pub use music::Track;
pub use probe::{MediaInfo, probe};
pub use project_choices::ProjectChoices;
pub use projects::{Project, ProjectEdit};
pub use skill_catalog::{is_auto_pickable, skill_catalog, skill_name};
pub use style::{Rule, Snapshot, Style, StyleEdit};
pub use template_from_video::{TemplateChoice, TemplateDraft, VideoLook};
pub use template_learned::{LearnedTemplate, Reference};
pub use template_tags::{ChosenTemplate, add_templates};
pub use templates::{Template, TemplateEdit, without_color_line};
pub use text::{one_line, slug};

/// Result of a library call.
pub type Result<T> = std::result::Result<T, Error>;

/// Reads and changes the files the user keeps between videos.
///
/// Reads always go to disk, so a file changed by hand shows up at once. Changes take turns.
#[derive(Debug)]
pub struct Library {
    built_in: PathBuf,
    community: Option<PathBuf>,
    user: PathBuf,
    writing: Mutex<()>,
}

impl Library {
    /// `built_in` holds the templates that ship with the app, `user` everything the user made.
    pub fn new(built_in: impl Into<PathBuf>, user: impl Into<PathBuf>) -> Self {
        Self { built_in: built_in.into(), community: None, user: user.into(), writing: Mutex::new(()) }
    }

    /// Also reads the templates the app got from the community site, kept in `folder`. They replace built-in ones
    /// with the same slug, and the user's own replace both.
    pub fn with_community(mut self, folder: impl Into<PathBuf>) -> Self {
        self.community = Some(folder.into());
        self
    }

    /// Held while a file is read, changed and written back.
    fn write_turn(&self) -> MutexGuard<'_, ()> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
