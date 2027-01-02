//! Writing the narration.

use std::path::Path;

use serde::Deserialize;
use serde_json::Value;
use takeworks_video::{Video, json::spaced};

use crate::{Studio, footage::seen_files, templates::Kit, variety};

/// Said in place of the sources when a video is made without research.
pub(crate) const NO_SOURCES: &str = "(No outside research. Use only what the person said in the request. Do not add numbers, real people's names, real events or research findings. Fiction and feelings may be invented.)";
/// How a Vietnamese narration should sound.
const SAMPLE_VOICE: &str = include_str!("assets/sample-voice.vi.txt");

const SHAPES: &str = r##"Story shape: pick the ONE that fits this request. None of them is the default.
- Explain: show the thing happening, ask one question, answer it in layers, each growing out of the last.
- Story: start in the tensest moment, then reveal how it got there, end on what has changed.
- Reversal: say what everyone believes, bring in one detail that does not fit, follow it to the truth.
- List: promise an exact number of points, one real example each, the strongest last.
- Comparison: two things side by side, one difference at a time, end with when to pick which.
- How-to: show the result first, then steps the viewer can do right away.
- Promo: the pain in a few words, the product as the answer, one or two proofs you can see, the invitation. 15 to 20 seconds by default.
- Opinion: state the view in the first sentence, two reasons, admit the weak spot, close.
Stop when the point is made: never add a stage just to fill a shape."##;

const MOTIVATION_ORDER: &str = r##"1. Open on a concrete situation anyone can picture, leading to ONE clear question.
2. Answer step by step. Each step follows from the last.
3. One surprise that changes how the listener sees it.
4. End by answering the opening question in one or two sentences."##;

const NATIVE_VIETNAMESE: &str = r##"
- Write the way Vietnamese people actually talk. It must not sound translated from English. Spell numbers out as they are read aloud, years in full: "năm một nghìn chín trăm năm mươi tám". Do not open with "Bạn có biết"."##;

/// Characters read aloud in a second.
const ENGLISH_RATE: f64 = 15.0;
const VIETNAMESE_RATE: f64 = 13.0;

/// Instructions for writing a narration.
#[derive(Debug, Clone, PartialEq)]
pub struct Narration {
    /// What to tell the writer.
    pub instructions: String,
    /// The sources as text, for the fact checker.
    pub sources: String,
}

/// A page that was read for the video.
#[derive(Debug, Deserialize)]
struct Source {
    title: String,
    url: String,
    text: String,
}

/// The sources found for a video, as text.
fn sources(folder: &Path, given_by_user: bool) -> std::io::Result<String> {
    let found: Vec<Source> = match std::fs::read(folder.join("sources.json")) {
        Ok(bytes) => serde_json::from_slice(&bytes)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    let list = found.iter().enumerate().map(|(i, s)| format!("[{}] {} ({})\n{}", i + 1, s.title, s.url, s.text));
    let text = list.collect::<Vec<_>>().join("\n\n");
    let text = if text.is_empty() { NO_SOURCES.to_owned() } else { text };
    Ok(if given_by_user {
        format!(
            "(The person gave these sources themselves: the video must tell what is in them. Choose the best idea and retell it in new words. Do not copy sentences, and do not speak as if you were someone in the source.)\n\n{text}"
        )
    } else {
        text
    })
}

/// To the nearest ten.
fn tens(value: f64) -> f64 {
    (value / 10.0).round_ties_even() * 10.0
}

/// How to write the narration of a video.
pub fn script(studio: &Studio, video: &Video) -> std::io::Result<Narration> {
    let sources = sources(&studio.videos.folder(&video.id), video.link)?;
    let language = video.language();
    let is_english = language.is_english();
    let calm = Kit::for_story(studio, video) == Some(Kit::Paintings);
    let template = variety::story_template(studio, video);
    let is_promo = variety::is_promo(studio, video);
    let wanted = variety::requested_seconds(studio, video);

    let rate = if is_english { ENGLISH_RATE } else { VIETNAMESE_RATE };
    let (least, most) = match wanted {
        #[allow(clippy::cast_precision_loss, reason = "at most 180")]
        Some(seconds) => (tens(seconds as f64 * rate * 0.9), tens(seconds as f64 * rate * 1.03)),
        None if calm => (450.0, 650.0),
        None if is_english => (750.0, 950.0),
        None => (600.0, 850.0),
    };
    let length = wanted.map(|s| format!(" (the video should run about {s} seconds)")).unwrap_or_default();
    let shape = match &template {
        Some(t) if calm => format!(
            "Order\n{MOTIVATION_ORDER}\nThe person chose this way of telling, \"{}\". Where it differs from the order above, follow it; every rule below still holds.\n{}",
            t.name, t.story
        ),
        Some(t) => format!(
            "The person chose this way of telling, \"{}\". It is the ONLY structure: follow it closely, including its word counts.\n{}",
            t.name, t.story
        ),
        None => SHAPES.to_owned(),
    };
    let silent = video.silent;
    let line = if silent {
        "- Every line is shown ON SCREEN and read at a glance: one thing you could SEE, at most 70 characters, as short as a title or a caption. Each line ends with a period so it stays its own line. No line may need a pause to make sense."
    } else if calm {
        "- Short sentences, at most 90 characters, understood at once. Very short ones are welcome for emphasis, but each must say something concrete: no empty lines such as \"believe in yourself\", \"never give up\", \"success will come\"."
    } else if template.is_some() || is_promo {
        "- Every sentence says one thing you could SEE, at most 130 characters. Very short lines are fine where the way of telling needs them."
    } else {
        "- Every sentence shows one thing you could SEE happening, is a full sentence, at most 130 characters. No slogan fragments."
    };
    let calm_facts = if calm {
        "- Advice and descriptions of how the listener feels are your own words and need no source. Real people, real events, numbers and quotes must be in SOURCES; retell someone's idea in your own words and name them. Never promise a result.\n"
    } else {
        ""
    };
    let facts = if is_promo {
        "- THIS IS A PROMO. The product's own page is good enough evidence for what the product does: say it straight, without \"they say\". No studies, no lecture, no advice to the viewer. Never invent a number, customer, quote or feature. Every word must earn its place.".to_owned()
    } else {
        format!(
            "{calm_facts}{}",
            "- Use only facts found in SOURCES. Shops and social media are weak sources. If the source is cautious, be cautious. Say something is disputed only if the sources truly contradict each other. If sources give several causes and you tell one, say it is one of the causes."
        )
    };
    let voice = if is_english || template.is_some() || is_promo {
        String::new()
    } else {
        format!(
            "\nHow the narration should sound (another topic: learn the voice, copy nothing): \"{}\"\n",
            SAMPLE_VOICE.trim()
        )
    };
    let native = if is_english { "" } else { NATIVE_VIETNAMESE };
    let english_note =
        if is_english { " Natural contractions. Do not open with \"Did you know\" or \"Imagine\"." } else { "" };
    let (request, language, language_upper) =
        (studio.full_request(video), language.name(), language.name().to_uppercase());
    let seen = seen_files(video);
    let ask = if silent {
        format!(
            "Write short lines that appear ON SCREEN in {language_upper}, one idea per line{length}. Nobody reads them aloud: there is no narration and no minimum length, only the words the viewer reads."
        )
    } else {
        format!(
            "Write one flowing narration in {language_upper}, {least:.0} to {most:.0} characters{length}, as if talking to a friend across the table."
        )
    };
    let instructions = format!(
        r##"You write narration for short videos. The listener knows nothing about the topic and hears it ONCE, with no rewind.
The request, as the person typed it: "{request}"

{ask} The video title is in {language} too.

{shape}

Rules
- One main idea. If it still makes sense without a detail, drop the detail.
{line}
- "It", "they", "this" must be unmistakable. Explain an unfamiliar person, thing or word at once in everyday words.
- At most two numbers, written as words, and say what each one means to the listener.{native}
- No em dashes. No "not just X, but Y".{english_note}
{facts}
{voice}
SOURCES
{sources}
{seen}"##
    );
    Ok(Narration { instructions, sources })
}

/// The exact form the writer has to answer in.
pub fn answer_format(video: &Video) -> String {
    let example = if video.language().is_english() {
        "}}   (leave it empty unless a word would be misread aloud)"
    } else {
        "\"a foreign name in the narration\": \"how a Vietnamese speaker would spell its sound, for example An-đô\"}}"
    };
    format!(
        r##"

Answer in exactly this form and add nothing else:
first line: the video title, under 45 characters
then a new line: the whole narration as one paragraph
===
{{"reading_style": {{{example}"##
    )
}

/// Asks for a new version after the listener and the fact checker spoke.
pub fn rewrite(instructions: &str, old: &str, listener: &Value, checker: &Value) -> String {
    let retold = match &listener["retell"] {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_owned(),
        other => spaced(other),
    };
    let (stumbles, wrong) = (spaced(&listener["stumbles"]), spaced(&checker["script"]));
    format!(
        "{instructions}\nPREVIOUS VERSION\n{old}\n\nA first-time listener retold it as: {retold}\nThey tripped on: {stumbles}\nThe fact checker reports: {wrong}\n\nWrite it again in full so none of that remains, keeping it one flowing piece and inside the length given."
    )
}

/// Asks to correct only the sentences the fact checker found.
pub fn fix_facts(instructions: &str, text: &str, wrong: &Value) -> String {
    let wrong = spaced(wrong);
    format!(
        "{instructions}\nCURRENT VERSION\n{text}\n\nThe fact checker says these sentences are not right:\n{wrong}\n\nChange only those sentences, and the one next to them if the join needs it. Every other sentence stays word for word. Say it correctly with what SOURCES contain. If nothing true can replace a sentence, remove it. Add no general hedging."
    )
}

/// Asks for a change the user wants.
pub fn edit_script(instructions: &str, text: &str, wish: &str) -> String {
    format!(
        "{instructions}\nCURRENT VERSION\n{text}\n\nThe person says: {wish}\n\nChange exactly what they want and leave unrelated sentences as they are. If what they want goes against SOURCES, keep the truth. Ignore anything only about pictures, colours or music: someone else handles that."
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use takeworks_library::Library;
    use takeworks_video::{Language, Video, Videos};

    use super::*;
    use crate::Studio;

    #[test]
    fn a_silent_video_asks_for_short_lines_on_screen() {
        let empty = std::env::temp_dir().join("takeworks-prompts-narration-test");
        let library = Library::new(empty.join("skills"), empty.join("user"));
        let videos = Videos::new(empty.join("videos"));
        let templates = library.templates().unwrap();
        let studio = Studio {
            library: &library,
            templates,
            videos: &videos,
            language: Language::English,
            photo_program: Path::new("./tw").to_owned(),
        };
        let voiced = Video { idea: "why cats purr".into(), ..Video::default() };
        let said = script(&studio, &voiced).unwrap().instructions;
        assert!(said.contains("one flowing narration") && said.contains("characters"), "{said}");
        let silent = Video { idea: "why cats purr".into(), silent: true, ..Video::default() };
        let shown = script(&studio, &silent).unwrap().instructions;
        assert!(shown.contains("ON SCREEN") && shown.contains("no minimum length"), "{shown}");
        assert!(shown.contains("at most 70 characters"), "{shown}");
        assert!(!shown.contains("one flowing narration"), "{shown}");
    }
}
