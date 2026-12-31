//! What an agent does while it works, told the same way for every agent.

use std::{path::Path, sync::LazyLock};

use regex::Regex;
use serde::Serialize;

/// Something that happened during a turn.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The agent starts to say something new.
    Speaks,
    /// More words of what it says.
    Words(String),
    /// It finished saying it.
    Spoke,
    /// It starts to write a file. The pieces that follow are JSON: the input of its tool.
    Writes,
    /// The next piece of that input.
    Piece(String),
    /// The file is on disk.
    Wrote,
    /// It does something the user may like to know.
    Does(Activity),
    /// It answered, and goes on because a message came in.
    Answered(String),
    /// What it used so far in this turn grew by this much.
    Used(Usage),
}

/// Tokens and money.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Usage {
    /// Tokens that were not read from a cache.
    pub tokens: u64,
    /// US dollars, when the agent says so.
    pub dollars: f64,
}

/// What the user sees while an agent works on the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    /// Writes the page for the first time.
    Draws,
    /// Changes the page.
    Edits,
    /// Has photos of the page taken.
    TakesPhotos,
    /// Looks at those photos.
    LooksAtPhotos,
    /// Reads a template.
    ReadsStyle,
    /// Reads the narration and when each word is said.
    ReadsTiming,
    /// Reads the page.
    ReadsPage,
    /// Waits because the model is busy.
    Waits,
}

static PHOTO: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(tw|takeworks-helper)(\.exe)? +photo\b"));
static TOOL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(tw|takeworks-helper)(\.exe)? +(run|wait|call)\b|tw-|args\.json"));

#[expect(clippy::expect_used, reason = "the patterns are fixed and every test uses them")]
pub(super) fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("a valid pattern")
}

/// Whether a command asks for photos.
pub(super) fn is_photo(command: &str) -> bool {
    PHOTO.is_match(command)
}

/// Whether a command or path belongs to a tool of the app. That tool says itself what it does.
pub(super) fn is_tool(text: &str) -> bool {
    TOOL.is_match(text)
}

/// The last part of a path or command.
pub(super) fn file_name(path: &str) -> &str {
    Path::new(path).file_name().and_then(|name| name.to_str()).unwrap_or_default()
}

/// What reading a file means.
pub(super) fn reading(file: &str) -> Activity {
    match file {
        _ if file.starts_with("see-") => Activity::LooksAtPhotos,
        _ if file.starts_with("style-") => Activity::ReadsStyle,
        "narration.json" => Activity::ReadsTiming,
        _ => Activity::ReadsPage,
    }
}

/// Remembers whether there is a page yet, and tells each activity once.
#[derive(Debug, Default)]
pub(super) struct Progress {
    has_page: bool,
    last: Option<Activity>,
}

impl Progress {
    pub fn new(has_page: bool) -> Self {
        Self { has_page, last: None }
    }

    /// The page is written or changed. `is_done`: it is on disk now.
    pub fn draws(&mut self, is_done: bool, events: &mut Vec<Event>) {
        let activity = if self.has_page { Activity::Edits } else { Activity::Draws };
        self.has_page |= is_done;
        self.does(activity, events);
    }

    pub fn does(&mut self, activity: Activity, events: &mut Vec<Event>) {
        if self.last.replace(activity) != Some(activity) {
            events.push(Event::Does(activity));
        }
    }
}
