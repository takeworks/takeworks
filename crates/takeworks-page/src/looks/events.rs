//! When each title and key word is on screen.

use serde::Serialize;
use takeworks_video::{CutNarration, Video};

use super::words::spoken;
use crate::text::{bare, round};

const TITLE_MIN: f64 = 1.2;
const TITLE_MAX: f64 = 3.0;
const KEY_MAX: f64 = 1.6;
const KEY_GAP: f64 = 0.35;
/// A scene starts this long before its first word.
const LEAD: f64 = 0.12;

/// What an event shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    /// The title of a scene.
    Title,
    /// A key word.
    Key,
}

/// Something large on screen.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Event {
    /// Title or key word.
    #[serde(rename = "type")]
    pub kind: EventKind,
    /// What it says.
    pub text: String,
    /// Number before a title, 0 for none.
    pub number: i64,
    /// First second.
    pub a: f64,
    /// Last second.
    pub b: f64,
}

impl Event {
    /// Its words with the number in front.
    pub fn label(&self) -> String {
        if self.number == 0 { self.text.clone() } else { format!("{}. {}", self.number, self.text) }
    }
}

pub(super) struct Title {
    pub text: String,
    number: i64,
    start: f64,
    end: f64,
}

fn scene_start(video: &Video, sentence: usize) -> f64 {
    video.sentences.get(sentence).map_or(video.duration, |s| s.start - LEAD)
}

/// Each scene that has a title. The first scene always has one.
pub(super) fn titles(video: &Video, narration: &CutNarration) -> Vec<Title> {
    let mut out = Vec::new();
    let mut sentence = 0;
    for (scene, part) in narration.scenes.iter().enumerate() {
        let start = if scene == 0 { 0.0 } else { scene_start(video, sentence).max(0.0) };
        sentence += part.sentence.len();
        let end =
            if sentence < video.sentences.len() { scene_start(video, sentence).max(start) } else { video.duration };
        let text = if part.subheading.is_empty() && scene == 0 { &video.name } else { &part.subheading };
        // the board at the end has its own words
        let is_board = !narration.stuck.is_empty() && scene + 1 == narration.scenes.len();
        if !text.is_empty() && !is_board {
            let (start, end) = (round(start, 3), round(end, 3));
            out.push(Title { text: text.clone(), number: part.number, start, end });
        }
    }
    out
}

/// A key word found in what is said.
struct Said {
    key: String,
    start: f64,
    end: f64,
}

/// Finds each key word after the one before it.
fn find_said(video: &Video, key_words: &[String]) -> Vec<Said> {
    let words = spoken(video);
    let plain: Vec<String> = words.iter().map(|word| bare(&word.text)).collect();
    let mut from = 0;
    let mut out = Vec::new();
    for key in key_words {
        let key: Vec<String> = key.split_whitespace().map(bare).filter(|word| !word.is_empty()).collect();
        if key.is_empty() {
            continue;
        }
        let Some(at) = plain[from..].windows(key.len()).position(|w| w == key).map(|i| from + i) else { continue };
        from = at + key.len();
        let text = words[at..from].iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
        out.push(Said {
            key: text.trim_matches(['.', ',', '!', '?', ';', ':', '…', '"', '“', '”']).to_owned(),
            start: words[at].start,
            end: words[from - 1].end,
        });
    }
    out
}

/// Titles and key words in order, never two at once.
pub fn events(video: &Video, narration: &CutNarration, key_words: &[String]) -> Vec<Event> {
    let keys = find_said(video, key_words);
    let board = narration.scenes.last().filter(|_| !narration.stuck.is_empty());
    let stop = board
        .map_or(video.duration, |board| scene_start(video, video.sentences.len().saturating_sub(board.sentence.len())));
    let mut out: Vec<Event> = titles(video, narration)
        .into_iter()
        .map(|title| {
            let next_key = keys.iter().map(|key| key.start).find(|start| *start >= title.start + TITLE_MIN);
            let end = (title.start + TITLE_MAX).min(next_key.unwrap_or(f64::INFINITY)).min(title.end);
            Event { kind: EventKind::Title, text: title.text, number: title.number, a: title.start, b: round(end, 3) }
        })
        .collect();
    let shown: Vec<(f64, f64)> = out.iter().map(|title| (title.a, title.b)).collect();
    for key in keys {
        let hits_title = shown.iter().any(|(from, to)| from - KEY_GAP < key.start && key.start < to - 0.01);
        if key.start >= stop - 0.3 || hits_title {
            continue;
        }
        let mut before: Option<&Event> = None;
        for event in out.iter().filter(|event| event.a <= key.start) {
            if before.is_none_or(|b| event.a > b.a) {
                before = Some(event);
            }
        }
        if before.is_some_and(|b| b.kind == EventKind::Key && key.start - b.a < KEY_GAP) {
            continue;
        }
        let end = (key.end + 0.25).max(key.start + 0.7).min(key.start + KEY_MAX).min(stop);
        out.push(Event {
            kind: EventKind::Key,
            text: narration.key_shown.get(&key.key).cloned().unwrap_or(key.key),
            number: 0,
            a: round(key.start, 3),
            b: round(end, 3),
        });
    }
    out.sort_by(|x, y| x.a.total_cmp(&y.a));
    for i in 1..out.len() {
        out[i - 1].b = out[i - 1].b.min(out[i].a);
    }
    out
}
