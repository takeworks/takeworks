//! Checks which sentences an agent wants to keep. What it writes as a caption has to be what is said there.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use takeworks_video::{CutNarration, CutScene};

use crate::{Word, matching::likeness, round, word::spoken};

/// Below this a caption is something else than what was heard.
const ALIKE: f64 = 0.5;

/// A sentence that stays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// Number of its first word.
    pub started: usize,
    /// Number of its last word.
    pub until: usize,
    /// Its caption.
    pub wording: String,
    /// Seconds of the original to leave out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skip: Vec<[f64; 2]>,
}

/// A cut that was checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// Title of the video.
    pub name: String,
    /// What stays, and what is shown over it.
    pub narration: CutNarration,
    /// What the agent has to put right.
    pub mistakes: Vec<String>,
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|n| n as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// A number written with digits only.
fn count(value: &Value) -> Option<usize> {
    value.as_u64().map(|n| n as usize).or_else(|| {
        let text = value.as_str().filter(|text| text.chars().all(|c| c.is_ascii_digit()))?;
        text.parse().ok()
    })
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).filter(|n: &f64| n.is_finite())
}

fn start(text: &str, length: usize) -> String {
    text.chars().take(length).collect()
}

fn items(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// Keeps what is right in the answer of an agent, and says what is wrong.
pub fn check_plan(answer: &Value, words: &[Word]) -> Plan {
    let (mut scenes, mut kept, mut mistakes): (Vec<CutScene>, Vec<Kept>, _) = (Vec::new(), Vec::new(), Vec::new());
    for scene in items(&answer["scenes"]) {
        let mut sentences = Vec::new();
        for sentence in items(&scene["sentence"]) {
            match check_sentence(sentence, words, kept.last(), &mut mistakes) {
                Ok(Some(sentence)) => {
                    sentences.push(json!(sentence));
                    kept.push(sentence);
                }
                Ok(None) => {}
                Err(mistake) => mistakes.push(mistake),
            }
        }
        if !sentences.is_empty() {
            let name = Some(text(&scene["name"])).filter(|name| !name.is_empty());
            scenes.push(CutScene {
                name: name.map_or_else(|| format!("Scene {}", scenes.len() + 1), |name| start(name, 40)),
                number: count(&scene["number"]).unwrap_or(0) as i64,
                subheading: start(text(&scene["subheading"]), 48),
                sentence: sentences,
                ..CutScene::default()
            });
        }
    }
    if scenes.is_empty() {
        mistakes.push("no sentence could be used".into());
    }
    let on_board = |line: &Value| {
        let at = count(&line["o"]).filter(|at| kept.iter().any(|s| (s.started..=s.until).contains(at)))?;
        Some(json!({"o": at, "wording": start(without_number(text(&line["wording"])), 48)}))
    };
    let key_words = items(&answer["key_words"]).iter().map(|word| text(word).trim());
    let size = number(&answer["caption_size"]).filter(|size| *size != 0.0).unwrap_or(1.0).clamp(0.7, 1.5);
    let mut narration = CutNarration {
        scenes,
        stuck: items(&answer["stuck"]).iter().filter_map(on_board).take(5).collect(),
        show_captions: answer["show_captions"] != false,
        key_words: key_words.filter(|word| !word.is_empty()).map(|word| start(word, 40)).take(20).collect(),
        ..CutNarration::default()
    };
    narration.other.insert("caption_size".into(), json!(size));
    let name = start(text(&answer["name"]), 60);
    narration.other.insert("name".into(), json!(name));
    Plan { name, narration, mistakes }
}

/// "2. Hot water" is "Hot water": the board has numbers of its own.
fn without_number(line: &str) -> &str {
    let rest = line.trim_start().trim_start_matches(|c: char| c.is_ascii_digit());
    let is_numbered = rest.len() < line.trim_start().len() && rest.starts_with(['.', ')', ':']);
    if is_numbered { rest[1..].trim_start() } else { line }
}

fn check_sentence(
    sentence: &Value,
    words: &[Word],
    before: Option<&Kept>,
    mistakes: &mut Vec<String>,
) -> Result<Option<Kept>, String> {
    let ends = (whole(&sentence["started"]), whole(&sentence["until"]), sentence["wording"].as_str());
    let (Some(from), Some(to), Some(wording)) = ends else {
        return Err(format!("broken sentence: {}", start(&sentence.to_string(), 80)));
    };
    let wording = wording.split_whitespace().collect::<Vec<_>>().join(" ");
    if wording.is_empty() {
        return Ok(None);
    }
    let shown = start(&wording, 50);
    let free = before.map_or(0, |before| before.until + 1);
    let range = usize::try_from(from).ok().zip(usize::try_from(to).ok());
    let Some((from, to)) = range.filter(|&(from, to)| free <= from && from <= to && to < words.len()) else {
        return Err(format!(
            "sentence \"{shown}\" has the numbers {from} to {to}, which overlap the one before or are not there"
        ));
    };
    let heard = &words[from..=to];
    let said: Vec<String> = heard.iter().map(Word::plain).collect();
    if likeness(&spoken(&wording).join(" "), &said.join(" ")) < ALIKE {
        let heard = heard.iter().map(|word| word.0.as_str()).collect::<Vec<_>>().join(" ");
        return Err(format!("sentence \"{shown}\" is not what words {from} to {to} say: \"{}\"", start(&heard, 80)));
    }
    if words[from].3 != words[to].3 {
        return Err(format!("sentence \"{shown}\" lies across two different parts"));
    }
    let mut skip = Vec::new();
    for range in items(&sentence["skip"]) {
        let (Some(a), Some(b)) = (number(&range[0]), number(&range[1])) else {
            mistakes.push(format!("broken \"skip\" in sentence \"{shown}\""));
            continue;
        };
        let (a, b) = (a.max(words[from].1 - 0.5), b.min(words[to].2 + 0.5));
        if b - a >= 0.1 {
            skip.push([round(a, 2), round(b, 2)]);
        }
    }
    Ok(Some(Kept { started: from, until: to, wording, skip }))
}
