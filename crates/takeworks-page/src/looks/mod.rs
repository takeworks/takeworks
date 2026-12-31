//! Whole looks for a cut video: title, key words, captions and picture treatment change together,
//! without an agent.
//!
//! A look template names one with `kind: <id>` in its header. What the look shows is data on the
//! video, so any look can draw it again. `looks.js` moves it as a pure function of time.

mod css;
mod events;
mod page;
mod words;

use takeworks_library::{ChosenTemplate, Template};
use takeworks_video::Video;

use crate::Font;

pub use events::{Event, EventKind, events};
pub use page::{TextChange, draw, text_changes};
pub use words::{SpokenWord, key_words, key_words_on_page, spoken};

/// A look the app draws itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Heavy type, one word at a time, full-screen key words.
    Slam,
    /// Serif type with a yellow marker.
    Editorial,
    /// Warm film with light leaks and handwriting.
    Leak,
    /// A split-flap board beside the picture.
    Board,
}

impl Look {
    const ALL: [Self; 4] = [Self::Slam, Self::Editorial, Self::Leak, Self::Board];

    /// Its name in templates and in the page.
    pub fn id(self) -> &'static str {
        match self {
            Self::Slam => "slam",
            Self::Editorial => "editorial",
            Self::Leak => "leak",
            Self::Board => "board",
        }
    }

    /// The look with this name.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|look| look.id() == id)
    }

    /// The look a template stands for. Once its captions or its pictures were replaced by another
    /// template, it no longer is one.
    pub fn of_template(chosen: &ChosenTemplate, templates: &[Template]) -> Option<Self> {
        if chosen.look.is_empty() || chosen.captions.is_empty() {
            return None;
        }
        Self::from_id(&templates.iter().find(|t| t.slug == chosen.slug)?.kind)
    }

    /// The look a cut video uses.
    pub fn of_video(video: &Video, templates: &[Template]) -> Option<Self> {
        let mut chosen = video.templates.iter().rev();
        if video.is_cut { chosen.find_map(|t| Self::of_template(t, templates)) } else { None }
    }

    /// Characters in one caption, compared with plain captions. `None` shows one word at a time.
    fn density(self) -> Option<f64> {
        match self {
            Self::Slam => None,
            Self::Editorial => Some(1.5),
            Self::Leak => Some(0.72),
            Self::Board => Some(0.8),
        }
    }

    /// Fonts to copy next to the page.
    pub fn fonts(self) -> &'static [Font] {
        match self {
            Self::Slam => &[("page", "Anton.ttf")],
            Self::Editorial => &[("page", "Fraunces.ttf")],
            Self::Leak => &[("page", "Anton.ttf"), ("fonts", "PatrickHand-Regular.ttf")],
            Self::Board => &[("page", "JetBrainsMono.ttf")],
        }
    }

    /// Names the CSS uses for the fonts, in the same order.
    fn font_names(self) -> &'static [&'static str] {
        match self {
            Self::Slam => &["Anton"],
            Self::Editorial => &["Fraunces"],
            Self::Leak => &["Anton", "Hand"],
            Self::Board => &["Mono"],
        }
    }
}
