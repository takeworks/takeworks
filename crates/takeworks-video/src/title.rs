//! Ids and titles of videos.

use std::sync::LazyLock;

use regex::Regex;

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());

/// Longest title made by the app.
const MAX_TITLE: usize = 60;

/// A random id. Never made from the user's words: those are private and change.
pub fn new_id() -> String {
    format!("v-{}", uuid::Uuid::new_v4().simple())
}

/// Trims a title to `max` characters without cutting a word in half.
pub fn cut_title(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let start: String = text.chars().take(max + 1).collect();
    match start.rsplit_once(' ') {
        Some((words, _)) => words.trim_end_matches([' ', ',', '.', ':', ';', '-']).to_owned(),
        None => text.chars().take(max).collect(),
    }
}

/// Shown until the agent names the video. Links make poor titles, so they are left out.
pub fn first_title(idea: &str) -> String {
    let words = LINK.replace_all(idea, " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.trim_matches([' ', ',', '.', ':', ';', '-']);
    if words.is_empty() { "Video".to_owned() } else { cut_title(words, MAX_TITLE) }
}

/// Videos are mentioned by title with `@`, so two must not share one.
pub fn unique_title(title: &str, taken: &[String]) -> String {
    let taken: Vec<String> = taken.iter().map(|t| t.to_lowercase()).collect();
    let mut candidate = title.to_owned();
    let mut n = 2;
    while taken.contains(&candidate.to_lowercase()) {
        candidate = format!("{title} {n}");
        n += 1;
    }
    candidate
}
