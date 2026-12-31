//! The parts an agent picks from the speech, and what it wants to show with each.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::Word;

/// What is shown with a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Numbers or a few words, each on a card.
    Numbers,
    /// A question in a chat, and its answer.
    Chat,
    /// Levels from the top down.
    Levels,
    /// Points one after the other.
    Steps,
}

/// Something that appears when it is said.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// The number of the word at which it appears.
    pub at: usize,
    /// The words on the screen.
    pub text: String,
    /// A line below, for numbers.
    #[serde(default)]
    pub small: String,
}

/// One part of the long video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipPlan {
    /// The number of the first word.
    pub first: usize,
    /// The number of the last word.
    pub last: usize,
    /// What is shown.
    pub kind: Kind,
    /// The title.
    pub title: String,
    /// Why it was picked.
    #[serde(default)]
    pub reason: String,
    /// The cards, levels or steps. In a chat: the answer.
    #[serde(default)]
    pub items: Vec<Item>,
    /// The first and the last word of the question in a chat.
    #[serde(default)]
    pub question: Option<(usize, usize)>,
    /// Words that were heard wrong, by their number.
    #[serde(default)]
    pub fixes: BTreeMap<usize, String>,
}

/// What an agent is asked, to get `count` parts.
pub fn question(count: usize, words: &[Word]) -> String {
    let (first, last) = (words.first().map_or(0.0, |w| w.start), words.last().map_or(0.0, |w| w.end));
    let ten_words = (last - first) / words.len().max(1) as f64 * 10.0;
    let speech: Vec<String> = words.iter().enumerate().map(|(n, word)| format!("{n}:{}", word.text)).collect();
    format!(
        r#"You make short videos. Below is what one person says in a long video, each word with its number.
Pick exactly the {count} best parts for {count} SEPARATE vertical videos. They must not overlap.

Each part
- Lasts 12 to 35 seconds (10 words take about {ten_words:.1} seconds). It starts at the beginning of a sentence and ends when a thought is complete. Somebody who has not seen the long video understands it.
- Opens with a sentence that makes people stop: a number, something strange, a story.
- Has the "kind" that suits the content best. The {count} parts should have different kinds when the content allows it:
  "numbers": there are numbers worth remembering. "items": 1 to 4 cards {{"at": number of the word at which the card appears, "text": "a number or 1 to 3 words", "small": "an explanation of less than 28 characters"}}
  "chat": the speaker tells what they asked or wrote to an AI or to somebody. "question": [first word, last word] of exactly the question that is spoken, "items": one entry {{"at": number of the word at which the answer is mentioned, "text": "the answer in less than 26 characters"}}
  "levels": there is a ranking, or something spreads from few to many. "items": 2 to 4 levels from the top to the bottom {{"at": .., "text": "less than 18 characters"}}
  "steps": points, reasons or steps one after the other. "items": 2 to 4 entries {{"at": .., "text": "less than 26 characters"}}
- "at" is when the speaker really mentions it. It is inside the part, and the numbers go up.
- "title": less than 34 characters, makes people curious and is true.
- "fixes": words in the part that were clearly heard wrong, names above all: {{"number of the word": "the right word"}}. Do not improve the language.
Write the words on the screen in EXACTLY the language the speaker uses. Use only what this person says, add no figures and no conclusions. Use no em dashes.

SPEECH:
{}

Answer with JSON only: {{"clips": [{{"first": 0, "last": 90, "kind": "numbers", "title": "..", "reason": "why you picked it", "items": [], "question": null, "fixes": {{}}}}]}}"#,
        speech.join(" ")
    )
}

/// What is wrong with a plan. Nothing: it can be used.
pub fn mistakes(plan: &ClipPlan, words: &[Word]) -> Vec<String> {
    let (first, last) = (plan.first, plan.last);
    if first >= last || last >= words.len() {
        return vec!["its words are not in the speech".into()];
    }
    let mut notes = Vec::new();
    let seconds = words[last].end - words[first].start;
    if !(9.0..=42.0).contains(&seconds) {
        notes.push(format!("it lasts {seconds:.0} seconds, it has to be 12 to 35"));
    }
    let allowed = match plan.kind {
        Kind::Numbers => 1..=usize::MAX,
        Kind::Chat => 1..=1,
        Kind::Levels | Kind::Steps => 2..=4,
    };
    if !allowed.contains(&plan.items.len()) {
        notes.push("it has too few or too many items".into());
    }
    let at: Vec<usize> = plan.items.iter().map(|item| item.at).collect();
    if !at.is_sorted() || at.iter().any(|at| !(first..=last).contains(at)) {
        notes.push("\"at\" has to go up and stay inside the part".into());
    }
    if plan.kind == Kind::Chat {
        let answer = at.first().copied().unwrap_or(usize::MAX);
        if !plan.question.is_some_and(|(from, to)| first <= from && from < to && to < answer) {
            notes.push("the question has to be inside the part and before the answer".into());
        }
    }
    let said = numbers(words[first..=last].iter().map(|word| word.text.as_str()));
    let shown = plan.items.iter().flat_map(|item| [item.text.as_str(), &item.small]).chain([plan.title.as_str()]);
    let strange: Vec<String> = numbers(shown).difference(&said).cloned().collect();
    if !strange.is_empty() {
        let strange = strange.join(", ");
        notes.push(format!("nobody says {strange} in this part, write numbers the way the speaker says them"));
    }
    notes
}

/// Every number in the texts, as digits only.
fn numbers<'a>(texts: impl IntoIterator<Item = &'a str>) -> BTreeSet<String> {
    let parts = texts.into_iter().flat_map(|text| text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')));
    parts.map(|part| part.replace(['.', ','], "")).filter(|digits| !digits.is_empty()).collect()
}

/// The parts in an agent's answer, once there are `count` and all can be used. Else a note to send it.
pub fn read_plans(answer: &str, count: usize, words: &[Word]) -> Result<Vec<ClipPlan>, String> {
    #[derive(Deserialize)]
    struct Answer {
        clips: Vec<ClipPlan>,
    }
    let json = answer.find('{').zip(answer.rfind('}')).and_then(|(from, to)| answer.get(from..=to));
    let clips = match json.map(serde_json::from_str::<Answer>) {
        Some(Ok(answer)) => answer.clips,
        Some(Err(e)) => return Err(format!("The last answer had the wrong form: {e}. Answer with JSON only.")),
        None => return Err("The last answer had no JSON. Answer with JSON only.".into()),
    };
    let mut notes = Vec::new();
    let mut good = Vec::new();
    for (n, clip) in clips.iter().enumerate() {
        let wrong = mistakes(clip, words);
        if wrong.is_empty() {
            good.push((clip.first, clip.last));
        }
        notes.extend(wrong.into_iter().map(|note| format!("part {}: {note}", n + 1)));
    }
    good.sort_unstable();
    if good.windows(2).any(|two| two[0].1 >= two[1].0) {
        notes.push("two parts overlap".into());
    }
    if clips.len() != count {
        notes.push(format!("there have to be exactly {count} parts"));
    }
    if notes.is_empty() {
        return Ok(clips);
    }
    let before = serde_json::to_string(&clips).unwrap_or_default();
    Err(format!("Your last answer was:\n{before}\nPlease correct: {}", notes.join("; ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_used_only_when_every_part_is_good() {
        let word = |n: u32| Word { start: f64::from(n), end: f64::from(n) + 0.8, text: format!("word{n}") };
        let words: Vec<Word> = (0..60).map(word).collect();
        let clip = |first: usize, last: usize| {
            format!(
                r#"{{"first":{first},"last":{last},"kind":"numbers","title":"A","items":[{{"at":{first},"text":"b"}}]}}"#
            )
        };
        let answer = |clips: &[String]| format!("Here:\n```json\n{{\"clips\": [{}]}}\n```", clips.join(","));
        assert_eq!(read_plans(&answer(&[clip(0, 15), clip(20, 40)]), 2, &words).unwrap().len(), 2);
        let note = |clips: &[String]| read_plans(&answer(clips), 2, &words).unwrap_err();
        assert!(note(&[clip(0, 15), clip(15, 40)]).contains("overlap"));
        assert!(note(&[clip(0, 15)]).contains("exactly 2"));
        assert!(note(&[clip(0, 3), clip(20, 40)]).contains("part 1: it lasts 4 seconds"));
        assert!(read_plans("} no {", 2, &words).unwrap_err().contains("JSON only"));
        assert!(question(2, &words).contains("10 words take about 10.0 seconds"));
    }
}
