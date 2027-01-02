//! What the agents are told when they write a narration and when they draw.
//!
//! Instructions are in English whatever language the video or the user uses. Nothing here asks an
//! agent: every function returns text.

mod arrange;
mod brand;
mod draw;
mod footage;
mod frame;
mod mentions;
mod message;
mod narration;
mod review;
mod style;
mod templates;
mod variety;

use std::path::PathBuf;

use takeworks_library::{Library, Template};
use takeworks_video::{Language, Video, Videos};

pub use arrange::{arrange, cut_scenes};
pub use brand::{missing as missing_brand_assets, note as brand_note};
pub use draw::{IMAGE_RULE, PHOTO_COMMAND, SATELLITE_NOTE, SILENT_NOTE, draw, keep_locked, talk};
pub use footage::{FOOTAGE_RULES, choose_footage, describe_footage, list_footage, place_clip};
pub use mentions::{MentionScope, Mentionable, add_documents, describe_mentions, find_mentions, place_references};
pub use message::{TemplatePart, message_request};
pub use narration::{Narration, answer_format, edit_script, fix_facts, rewrite, script};
pub use review::{checker, listener, report_language};
pub use style::{
    ReadStyle, StyleQuestion, StyleReading, question as style_question, remember as remember_style_reading,
};
pub use templates::{Kit, look_text};
pub use variety::{is_promo, launch_pictures, requested_seconds, wants_3d};

/// What the prompts need to know besides the video.
#[derive(Debug)]
pub struct Studio<'a> {
    /// The user's library.
    pub library: &'a Library,
    /// Every template, read once.
    pub templates: Vec<Template>,
    /// Every video.
    pub videos: &'a Videos,
    /// Language of the app's own buttons.
    pub language: Language,
    /// The program that takes photos of a page.
    pub photo_program: PathBuf,
}

impl Studio<'_> {
    /// A template by its slug.
    pub fn template(&self, slug: &str) -> Option<&Template> {
        self.templates.iter().find(|t| t.slug == slug)
    }

    fn talk_language(&self, video: &Video) -> &'static str {
        video.talk_language(self.language).name()
    }

    /// The request together with what the user mentioned, attached and always wants.
    pub fn full_request(&self, video: &Video) -> String {
        format!("{}{}{}", video.idea, describe_mentions(self, video, MentionScope::All), style::brief(video))
    }
}
