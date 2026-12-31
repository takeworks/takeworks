//! Makes videos and templates: decides what comes next, and lets the agents and tools do it.
//!
//! - [`Crew`]: the agent the user chose, ready to be asked.
//! - [`Camera`]: takes pictures of a page.
//! - [`Maker`]: works on one video, from the idea to the file.
//! - [`Productions`]: every video, while the app is open.
//! - [`LongVideo`]: makes vertical videos from the best parts of a long one.
//! - [`TemplateJobs`]: learns a template from a video, reviews one, and draws its demo pictures.

mod answer;
mod camera;
mod crew;
mod error;
mod events;
mod long_video;
mod maker;
mod new_names;
mod old_drafts;
mod outside;
mod problem;
mod production;
mod templates;
#[cfg(test)]
mod testing;
mod text;
mod work;

use std::{path::PathBuf, sync::Arc};

use takeworks_library::Library;
use takeworks_narration::Narrator;
use takeworks_sources::{Imagery, Web, YtDlp};
use takeworks_speech::Recognizer;
use takeworks_video::Videos;

pub use camera::Camera;
pub use crew::{Ask, Crew, Spent, active_agent};
pub use error::Error;
pub use events::Events;
pub use long_video::{LongVideo, Made, Wish};
pub use maker::{ByHand, Drawing, FillIn, Maker, NewVideo, RECORDINGS, idea_of_recording};
pub use new_names::bring_folders;
pub use old_drafts::clear_old_drafts;
pub use outside::{Host, Tool};
pub use production::{Live, Production, Productions};
pub use templates::{Progress, Review, State, TemplateJobs, TemplateWork, what_a_video_shows};

/// Result of a call into the pipeline.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Everything the work needs.
#[derive(Debug, Clone)]
pub struct Desk {
    /// What the user keeps between videos.
    pub library: Arc<Library>,
    /// Every video.
    pub videos: Videos,
    /// Who is asked.
    pub crew: Arc<Crew>,
    /// Reads videos on the web.
    pub reader: Arc<YtDlp>,
    /// Hears speech.
    pub recognizer: Recognizer,
    /// Takes pictures of pages.
    pub camera: Camera,
    /// Every video, with the work on it.
    pub productions: Arc<Productions>,
    /// Reads pages on the web.
    pub web: Web,
    /// Satellite pictures.
    pub imagery: Arc<Imagery>,
    /// What ships with the app.
    pub places: Places,
    /// The program around this.
    pub host: Arc<dyn Host>,
    /// Records what a video says.
    pub narrator: Narrator,
    /// Held while a voice is recorded: two at once take too much memory.
    pub recording: Arc<tokio::sync::Mutex<()>>,
}

/// Folders that ship with the app.
#[derive(Debug, Clone)]
pub struct Places {
    /// The folder with `page`, the scripts and fonts that go next to a page, and `fonts`, those only some looks need.
    pub assets: PathBuf,
    /// Kits an agent can draw with, and the sounds.
    pub kits: PathBuf,
}
