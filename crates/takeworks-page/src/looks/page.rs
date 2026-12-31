//! Draws a look on the plain page of a cut video, and reads back text the user changed on it.

use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::json;
use takeworks_video::{CutNarration, Edit, Video, json::spaced};

use super::{Event, EventKind, Look, css, css::Canvas, events::events, words::spoken};
use crate::{
    block,
    captions::{self, Caption, Markup},
    edits,
    text::{escape, round, unescape},
};

const SCRIPT: &str = include_str!("../assets/looks.js");
const FRAMES_PER_SECOND: f64 = 30.0;
/// A word shorter than this cannot be read, so it stays with the next one.
const MIN_WORD: f64 = 0.2;
/// Longest text the editor keeps to find an element again.
const FINGERPRINT: usize = 60;

static SUBHEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<div class="subheading".*?</div>"#).unwrap());
static SUBHEADING_MOVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r##"(?m)^tl\.from\("#t\d+".*\n"##).unwrap());
static BODY_MOVE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?m)^tl\.set\("body".*\n"#).unwrap());
static SHOWN_TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?s)<span class="t">(.*?)</span>"#).unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\. ").unwrap());

/// One word for each caption. Words said too fast to read stay together.
fn single_words(video: &Video) -> Vec<Caption> {
    let mut out: Vec<Caption> = Vec::new();
    for sentence in &video.sentences {
        let one = Video { sentences: vec![sentence.clone()], ..Video::default() };
        let mut group: Vec<(String, f64)> = Vec::new();
        for word in spoken(&one) {
            group.push((word.text, word.start));
            if word.end - group[0].1 >= MIN_WORD {
                out.push(caption(&std::mem::take(&mut group), word.end));
            }
        }
        // too short to stand alone: joins the caption before it
        if let (false, Some(before)) = (group.is_empty(), out.last_mut()) {
            let rest = caption(&group, sentence.end);
            before.text = format!("{} {}", before.text, rest.text);
            before.words.extend(rest.words);
            before.end = rest.end;
        }
    }
    out
}

fn caption(words: &[(String, f64)], end: f64) -> Caption {
    Caption {
        text: words.iter().map(|(word, _)| word.as_str()).collect::<Vec<_>>().join(" "),
        start: words[0].1,
        end,
        words: words.iter().map(|(_, start)| *start).collect(),
    }
}

/// Times when two people are stacked in the frame.
fn two_people(video: &Video) -> Vec<[f64; 2]> {
    let pairs = video.segments.iter().filter(|(_, _, people)| *people == 2);
    pairs.map(|(a, b, _)| [round(a / FRAMES_PER_SECOND, 3), round(b / FRAMES_PER_SECOND, 3)]).collect()
}

fn elements(look: Look, events: &[Event], duration: f64, canvas: Canvas, pairs: &[[f64; 2]]) -> Vec<String> {
    let rows = canvas.board().rows;
    let mut odd = false;
    let mut out = Vec::new();
    for (i, event) in events.iter().enumerate() {
        let next = events.get(i + 1).map(|next| next.a);
        let is_key = event.kind == EventKind::Key;
        let mut end = event.b;
        if look == Look::Board {
            // the board stays up between words
            end = next.unwrap_or(duration);
        }
        if is_key && look == Look::Slam {
            end = end.min(event.a + 0.62);
            end = next.filter(|next| next - end < 0.4).unwrap_or(end);
            odd = !odd;
        }
        // with two people stacked, the top strip is a face
        let fills_frame = look == Look::Board || look == Look::Slam && is_key;
        let is_low = !fills_frame
            && canvas.tallness() > 1.2
            && pairs
                .iter()
                .any(|[from, to]| (*from <= event.a && event.a < *to) || (event.a <= *from && *from < event.b));
        let class = format!(
            "{}{}{}",
            if is_key { "key" } else { "title" },
            if is_key && !odd { " odd" } else { "" },
            if is_low { " low" } else { "" }
        );
        let text = format!("<span class=\"t\">{}</span>", escape(&event.label()));
        let content = match look {
            Look::Slam => text,
            Look::Editorial => format!("<i class=\"rule\"></i>{text}"),
            Look::Leak if is_key => format!(
                "{text}<svg viewBox=\"0 0 520 34\"><path pathLength=\"1\" d=\"M6 20C90 6 150 30 238 17S400 8 514 22\"/></svg>"
            ),
            Look::Leak => text,
            Look::Board => format!("<div class=\"grid\" data-rows=\"{rows}\"></div>{text}"),
        };
        out.push(format!(
            "<div class=\"clip lk {class}\" data-start=\"{:.3}\" data-duration=\"{:.3}\">{content}</div>",
            event.a,
            (end - event.a).max(0.05)
        ));
    }
    out
}

/// Turns the plain page of a cut video into a look. `line_length` is the length of a plain caption
/// in characters.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    reason = "lengths of short texts"
)]
pub fn draw(
    look: Look,
    video: &Video,
    narration: &CutNarration,
    key_words: &[String],
    page: &str,
    line_length: usize,
) -> String {
    const SHADE: &str = "<div class=\"tw-shade\"></div>";
    const SOURCE_LINE: &str = "<div class=\"clip tw-source\"";
    let canvas = Canvas::new(video.frame(), video.frame().tallness() > 1.6 && video.has_safe_zone());
    let events = events(video, narration, key_words);
    let pairs = two_people(video);

    let page = captions::remove_elements(page);
    let page = SUBHEADING.replace_all(&page, "");
    let mut page = SUBHEADING_MOVE.replace_all(&page, "").into_owned();
    if look == Look::Board {
        page = BODY_MOVE.replace_all(&page, "").into_owned();
    }
    let lines = match look.density() {
        _ if !narration.show_captions => Vec::new(),
        None => single_words(video),
        Some(density) => {
            let max = ((line_length as f64 * density) as usize).max(8);
            video.sentences.iter().flat_map(|sentence| captions::split(sentence, max)).collect()
        }
    };
    let mut added = elements(look, &events, video.duration, canvas, &pairs);
    added.extend(captions::elements(&lines, Markup::Timed, video.duration));
    if look == Look::Leak {
        let light = "<div class=\"fx leak\"></div><div class=\"fx vignette\"></div><div class=\"fx grain\"></div>";
        page = page.replacen(SHADE, &format!("{SHADE}{light}"), 1);
    }
    page = page.replacen(SOURCE_LINE, &format!("{}\n{SOURCE_LINE}", added.join("\n")), 1);

    let keys: Vec<[f64; 2]> = events.iter().filter(|e| e.kind == EventKind::Key).map(|e| [e.a, e.b]).collect();
    let data = spaced(&json!({"look": look.id(), "keys": keys, "pairs": pairs}));
    let css = css::css(look, canvas);
    let block =
        format!("\n<!--tw-look--><style>{css}</style><script>const LOOK={data};\n{SCRIPT}</script><!--/tw-look-->");
    block::insert_at_end(&page, &block)
}

/// Text on a look that no longer says what the video's data says.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum TextChange {
    /// A scene has a new title.
    Title {
        /// Position of the scene.
        scene: usize,
        /// The new title.
        text: String,
    },
    /// A key word is shown differently.
    Key {
        /// The word as it is said.
        word: String,
        /// What to show instead.
        text: String,
    },
}

/// Titles and key words retyped by hand, or changed on the page by an agent. They move into the
/// video's data, so the next look shows them too. `page` is the page when it has a look.
pub fn text_changes(
    video: &Video,
    narration: &CutNarration,
    key_words: &[String],
    page: Option<&str>,
) -> Vec<TextChange> {
    let events = events(video, narration, key_words);
    let shown: Vec<String> = page
        .map(|page| {
            let page = edits::remove(page);
            let text = |html: &str| {
                let text = TAG.replace_all(html, "").into_owned();
                unescape(&text).split_whitespace().collect::<Vec<_>>().join(" ")
            };
            SHOWN_TEXT.captures_iter(&page).map(|found| text(&found[1])).collect()
        })
        .unwrap_or_default();
    let mut changes: Vec<(String, String)> = Vec::new();
    if shown.len() == events.len() {
        let on_page = events.iter().zip(shown).filter(|(event, text)| !text.is_empty() && *text != event.label());
        changes.extend(on_page.map(|(event, text)| (event.label(), text)));
    }
    changes.extend(video.manual_edits.iter().filter_map(typed_text));

    let mut scenes = narration.scenes.clone();
    let mut key_shown = narration.key_shown.clone();
    let mut out = Vec::new();
    for (old, text) in changes {
        let matches = |(i, scene): &(usize, &takeworks_video::CutScene)| {
            let title = if scene.subheading.is_empty() && *i == 0 { &video.name } else { &scene.subheading };
            let label = if scene.number == 0 { title.clone() } else { format!("{}. {title}", scene.number) };
            label == old || old.chars().count() == FINGERPRINT && scene.subheading.starts_with(&old)
        };
        if let Some(scene) = scenes.iter().enumerate().find(matches).map(|(i, _)| i) {
            let text = if scenes[scene].number == 0 { text } else { NUMBER.replace(&text, "").into_owned() };
            scenes[scene].subheading.clone_from(&text);
            out.push(TextChange::Title { scene, text });
        } else {
            // the user may be changing a word that was changed before
            let word = key_shown.iter().find(|(_, shown)| **shown == old).map_or(old, |(word, _)| word.clone());
            key_shown.insert(word.clone(), text.clone());
            out.push(TextChange::Key { word, text });
        }
    }
    out
}

fn typed_text(edit: &Edit) -> Option<(String, String)> {
    if edit.class.as_deref() != Some("t") {
        return None;
    }
    let text = edit.text.as_ref()?.split_whitespace().collect::<Vec<_>>().join(" ");
    let old = edit.words.clone().filter(|old| !old.is_empty()).unwrap_or_else(|| "\0".to_owned());
    (!text.is_empty()).then_some((old, text))
}
