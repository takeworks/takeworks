//! Hears a part of an online video word by word, and lets the agent choose the sentences to keep.

use std::{fmt::Write, path::Path, time::Duration};

use serde_json::{Map, Value};
use takeworks_cut::{FPS, Loudness, Part, Piece, Plan, Word, check_plan, plain, settle};
use takeworks_programs::{Run, arguments};
use takeworks_sound::Wav;
use takeworks_video::{CutNarration, Video, cut_title, json::spaced};

pub(super) use super::cut::clock;
use super::{
    Maker, Question,
    find_part::{lines, part_folder, with_clock},
    voice::read_json,
    write_json,
};
use crate::{Error, Result, answer, work::busy};

/// The recorder adds this much silence, so that the first word is not missed.
const LEAD: f64 = 0.3;

/// The sound of a downloaded part: both sides in turn.
pub(super) fn read_sound(build: &Path, number: usize) -> Result<Vec<i16>> {
    Ok(Wav::read(&part_folder(build, number).join("sound.wav"))?.samples)
}

fn two_digits(second: f64) -> f64 {
    super::rounded(second, 2)
}

/// Turns a refusal of ffmpeg or the recognizer into words for the user.
fn not_heard(e: takeworks_programs::Error) -> Error {
    match e {
        takeworks_programs::Error::Failed { reason, .. } => Error::PartNotHeard(reason),
        takeworks_programs::Error::NotStarted { reason, .. } => Error::PartNotHeard(reason.to_string()),
        other => other.into(),
    }
}

impl Maker {
    /// Asks for an object three times, and says what was wrong.
    pub(super) async fn ask_carefully(&self, log: &str, prompt: &str) -> Result<Value> {
        let question = Question { effort: "medium", seconds: 420, may_search: false };
        let mut again = "";
        for _ in 0..3 {
            let prompt = format!("Answer directly in text, use no tools. Return only JSON.\n\n{prompt}{again}");
            let said = self.ask(question, &prompt).await?;
            self.log(log, &said);
            if let Some(found) = answer::first_object(&said) {
                return Ok(Value::Object(found));
            }
            again = "\n\nYour last answer was not one valid JSON object. Return exactly one object, check every bracket, and write nothing after it.";
        }
        Err(Error::Refused("The agent answered three times but the app couldn't read it. Press Try again"))
    }

    /// Hears the parts and chooses what to keep.
    pub(super) async fn pick_sentences(&self) -> Result<()> {
        self.hear_parts().await?;
        self.production.step("Picking the lines to keep");
        let answer = self.choose_sentences("").await?;
        self.production.change(|video| video.answer = Some(answer).filter(|answer| !answer.is_empty()));
        Ok(())
    }

    async fn hear_parts(&self) -> Result<()> {
        let build = self.production.folder().join("build");
        let language = self.production.read(|video| video.origin.as_ref().and_then(|origin| origin.language.clone()));
        let language = language.filter(|language| !language.is_empty()).unwrap_or_else(|| "auto".into());
        let parts = self.parts();
        let mut words: Vec<Word> = Vec::new();
        for (number, &part) in parts.iter().enumerate() {
            let is_first = number == 0;
            self.production.step(if is_first { "Listening word by word" } else { "Listening to the next part" });
            let (recognizer, language, folder) =
                (self.desk.recognizer.clone(), language.clone(), part_folder(&build, number));
            let heard = busy(move |stop| {
                let (from, to) = (part.start - part.offset, part.end - part.offset);
                let (sound, clear) = (folder.join("sound.wav"), folder.join("heard.wav"));
                let exact = format!("atrim={from}:{to},asetpts=PTS-{from}/TB,aresample=48000:async=1:first_pts=0");
                let part = arguments!["-copyts", "-i", folder.join("source.m4a"), "-af", exact, "-ac", "2", &sound];
                let patience = Duration::from_secs(900);
                Run::ffmpeg(part).patience(patience).wait(stop).map_err(not_heard)?;
                let pad = "adelay=300,apad=pad_dur=0.5";
                let words = arguments!["-i", sound, "-ar", "16000", "-ac", "1", "-af", pad, &clear];
                Run::ffmpeg(words).patience(patience).wait(stop).map_err(not_heard)?;
                recognizer.words(&clear, &language, stop).map_err(not_heard)
            });
            words.extend(heard.await?.into_iter().filter_map(|word| {
                // sounds are described in brackets
                if plain(&word.text).is_empty() || word.text.starts_with(['[', '(']) {
                    return None;
                }
                let (start, end) = ((word.start - LEAD).max(0.0), (word.end - LEAD).max(0.0));
                let end = part.start + end.max(start + 0.06);
                Some(Word(word.text, two_digits(part.start + start), two_digits(end), number))
            }));
        }
        if words.len() < 8 {
            return Err(Error::Refused("No speech found in this part"));
        }
        busy(move |_| {
            let loudness = (0..parts.len()).map(|number| Ok(Loudness::of(&read_sound(&build, number)?, 2)));
            settle(&mut words, &parts, &loudness.collect::<Result<Vec<_>>>()?);
            write_json(&build.join("words.json"), &words)
        })
        .await
    }

    /// Lets the agent choose. `wish` is what the user said about the cut there is. Returns what the agent says.
    pub(super) async fn choose_sentences(&self, wish: &str) -> Result<String> {
        let build = self.production.folder().join("build");
        let (video, parts, wish) = (self.video(), self.parts(), wish.to_owned());
        let request = self.full_request().await?;
        let language = video.talk_language(self.app_language()).name();
        let (words, prompt) = busy(move |_| {
            let material = Material::read(&build, &parts)?;
            let prompt = material.question(&video, &parts, &request, &wish, language);
            Ok((material.words, prompt))
        })
        .await?;
        let mut mistakes = String::new();
        let mut last: Option<(Value, Plan)> = None;
        for _ in 0..2 {
            let answer = self.ask_carefully("2-choose", &format!("{prompt}{mistakes}")).await?;
            let plan = check_plan(&answer, &words);
            mistakes = format!(
                "\n\nYour last answer had these mistakes. Fix them and return the complete JSON:\n- {}",
                plan.mistakes.iter().take(12).cloned().collect::<Vec<_>>().join("\n- ")
            );
            let is_right = plan.mistakes.is_empty();
            last = Some((answer, plan));
            if is_right {
                break;
            }
        }
        let nothing = Error::Refused("The agent couldn't pick any lines from this part. Press Try again");
        let (answer, plan) = last.filter(|(_, plan)| !plan.narration.scenes.is_empty()).ok_or(nothing)?;
        self.production.change(|video| {
            let sentences = plan.narration.scenes.iter().flat_map(|scene| &scene.sentence);
            video.script = sentences.filter_map(|sentence| Some(sentence["wording"].as_str()?.to_owned())).collect();
            video.name = cut_title(if plan.name.is_empty() { &video.name } else { &plan.name }, 60);
            video.narration = Some(plan.narration);
        });
        Ok(answer["answer"].as_str().unwrap_or_default().replace('—', ",").trim().to_owned())
    }
}

/// Whether a cut shows the same, apart from the words a look makes large.
pub(super) fn is_same_cut(a: Option<&CutNarration>, b: Option<&CutNarration>) -> bool {
    let plain = |narration: Option<&CutNarration>| {
        let mut narration = narration.cloned().unwrap_or_default();
        narration.key_words.clear();
        // 1 and 1.0 are the same size
        let size = narration.other.remove("caption_size").and_then(|size| size.as_f64()).unwrap_or(1.0);
        (narration, size)
    };
    plain(a) == plain(b)
}

/// What the agent chooses from.
struct Material {
    words: Vec<Word>,
    /// The captions of the site.
    captions: Vec<(f64, String)>,
    /// Pauses of a second or more, in seconds of the original.
    pauses: Vec<[f64; 2]>,
    /// The cut there is.
    pieces: Vec<Piece>,
}

impl Material {
    fn read(build: &Path, parts: &[Part]) -> Result<Self> {
        let mut pauses = Vec::new();
        for (number, part) in parts.iter().enumerate() {
            // a part without its sound has no pauses to tell of
            let Ok(sound) = read_sound(build, number) else { continue };
            #[allow(clippy::cast_precision_loss, reason = "hundredths of a second in a short sound")]
            let second = |step: usize| two_digits(part.start + step as f64 / 100.0);
            pauses.extend(Loudness::of(&sound, 2).pauses(100).into_iter().map(|(a, b)| [second(a), second(b)]));
        }
        let pieces = build.join("pieces.json");
        Ok(Self {
            words: read_json(&build.join("words.json"))?,
            captions: read_json(&build.join("captions.json"))?,
            pauses,
            pieces: if pieces.is_file() { read_json(&pieces)? } else { Vec::new() },
        })
    }

    /// Every word with its number, in lines that start with their time.
    fn numbered(&self) -> String {
        let line = |(i, words): (usize, &[Word])| {
            let words: Vec<String> =
                words.iter().enumerate().map(|(k, word)| format!("{}:{}", i * 14 + k, word.0)).collect();
            format!("[{}] {}", clock(self.words[i * 14].1), words.join(" "))
        };
        self.words.chunks(14).enumerate().map(line).collect::<Vec<_>>().join("\n")
    }

    /// Where each moment of the current clip comes from, so that "at 0:03" can be found in the original.
    #[allow(clippy::cast_precision_loss, reason = "numbers of pictures")]
    fn current_clip(&self, parts: &[Part]) -> String {
        let seconds = |pictures: usize| pictures as f64 / FPS as f64;
        let piece = |piece: &Piece| {
            let start = parts.get(piece.part)?.start;
            Some(format!(
                "{:.2} to {:.2} = {:.2} to {:.2}",
                seconds(piece.at),
                seconds(piece.at + piece.count),
                start + seconds(piece.from),
                start + seconds(piece.from + piece.count)
            ))
        };
        let pieces: Vec<String> = self.pieces.iter().filter_map(piece).collect();
        if pieces.is_empty() {
            return String::new();
        }
        format!("CURRENT CLIP, seconds of the clip = seconds of the original: {}\n", pieces.join("; "))
    }

    fn question(&self, video: &Video, parts: &[Part], request: &str, wish: &str, language: &str) -> String {
        let added = video.cut_instructions.as_deref().filter(|added| !added.is_empty() && wish.is_empty());
        let added = added.map(|added| format!("They added: {added}")).unwrap_or_default();
        let current = video.narration.as_ref().filter(|_| !wish.is_empty()).map(|narration| {
            format!(
                "Current cut (JSON): {}\nThe person watched it and says: <message>{wish}</message>\nChange exactly what they ask and keep the rest.",
                spaced(narration)
            )
        });
        let origin = video.origin.clone().unwrap_or_default();
        let mut pauses = String::new();
        for (i, [from, to]) in self.pauses.iter().take(80).enumerate() {
            let _ = write!(pauses, "{}{from:.2} to {to:.2}", if i > 0 { ", " } else { "" });
        }
        let (clip, honest) = if wish.is_empty() {
            (String::new(), "")
        } else {
            (
                self.current_clip(parts),
                "Say plainly what they asked for that cutting cannot do, such as drawing new pictures.",
            )
        };
        format!(
            r#"You make a short video by CUTTING an original video. Picture and voice belong to the people in it; you write no new words for them.
<request>{request}</request>
{added}
{current}
Original video: "{name}" by {channel}.
{parts}

LISTENING 1, every word numbered, each line starts with its time in the original:
{numbered}

PAUSES of a second or more, in seconds of the original: {pauses}
{clip}
LISTENING 2 (YouTube captions, >> means the speaker changes):
{captions}

How to do it
- Choose the sentences to keep, in time order. Someone who never saw the original must follow it from start to end, and the first sentence must get to the point at once.
- Drop: stumbles and repeats, um and uh, a listener's stray "yes" or "right" ("ừ", "dạ", "vâng"), side stories, long examples that are not needed. Never cut so that the speaker seems to mean something else.
- If they make a number of points, one scene per point, all of them present. If a passage sums the points up, use it as the last scene.
- Length: as asked, if they said. Otherwise stop when the points are made, usually 45 to 110 seconds (about 4 Vietnamese syllables or 2.5 English words a second).
- Each "sentence" is one whole sentence, at most 160 characters, with the numbers of its first and last word from LISTENING 1. "wording" is the caption: exactly what they said, in the language they speak, fixing misheard words by comparing both listenings and the sense of the whole, with punctuation. Do not rewrite or add ideas.
- "skip" (optional, in a "sentence"): parts to take out by exact time, [[from, to]] in seconds of the original, for a breath, a long pause or dead air at the start of or inside that sentence. Use it whenever they point at such a moment, and for a pause over 1.5 seconds that is not there for effect. Leave about 0.15 seconds of the pause on each side, and never cover a spoken word. You are not limited to word marks.
- "subheading" is the title shown on screen, under 34 characters, in the language spoken in the video, taken from what they said. "number" is the number of the point (1, 2, 3), 0 when the scene is not a point. Leave "subheading" empty for the opening scene unless it is needed.
- "stuck": only when the last scene sums the points up. Each item is a line that appears on the summary board when they mention it: "o" is the number of the word at that moment, "wording" under 34 characters. Otherwise [].
- "key_words": the words that should hit hardest on screen, copied exactly from "wording", one to three words each, in order, at most one every 2 seconds. Always give them; the person decides later how they look.
- "show_captions": false only if they asked for no captions. "caption_size": caption size compared with normal, 0.7 to 1.5.
- "answer": in {language}, 2 to 5 short plain sentences to the person, no em dashes: from where to where you cut, what you dropped, anything you added that they did not mention. {honest}
JSON: {{"name": "video title under 48 characters, in the language of the video", "scenes": [{{"name": "scene name, 2 to 5 words", "number": 0, "subheading": "", "sentence": [{{"started": 0, "until": 12, "wording": "..."}}]}}], "stuck": [{{"o": 0, "wording": "..."}}], "key_words": ["..."], "show_captions": true, "caption_size": 1, "answer": "..."}}"#,
            current = current.unwrap_or_default(),
            name = origin.name,
            channel = origin.channel,
            parts = about_parts(parts, &video.other),
            numbered = self.numbered(),
            pauses = if pauses.is_empty() { "none" } else { &pauses },
            captions = with_clock(&lines(&self.captions, 16)),
        )
    }
}

/// Which parts of the original were downloaded and why, so that the agent explains gaps honestly.
fn about_parts(parts: &[Part], other: &Map<String, Value>) -> String {
    let parts: Vec<String> = parts.iter().map(|p| format!("{} to {}", clock(p.start), clock(p.end))).collect();
    let why = match other.get("why_parts").and_then(Value::as_str).filter(|why| !why.is_empty()) {
        Some(why) => format!(" Why these parts: {why}"),
        None => " No reason was recorded, do not guess.".into(),
    };
    format!(
        "Only {} was downloaded. The rest of the original was NOT downloaded; it is not lost or missing speech.{why} When you tell the person, use exactly this reason and its proper names.",
        parts.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_agent_gets_every_word_with_its_number() {
        let words = (0..15).map(|i| Word(format!("w{i}"), 60.0 + f64::from(i), 61.0, 0)).collect();
        let pieces = vec![Piece { part: 0, from: 30, count: 60, at: 0 }];
        let material = Material { words, captions: vec![(61.0, "hello".into())], pauses: vec![[62.0, 63.5]], pieces };
        let parts = [Part { start: 60.0, end: 90.0, offset: 0.0 }];
        let video = Video {
            cut_instructions: Some("only tea".into()),
            narration: Some(CutNarration::default()),
            ..Video::default()
        };
        let first = material.question(&video, &parts, "cut", "", "English");
        assert!(first.contains("[1:00] 0:w0 1:w1") && first.contains("\n[1:14] 14:w14\n"), "{first}");
        assert!(first.contains("They added: only tea") && first.contains("original: 62.00 to 63.50\n"));
        assert!(!first.contains("CURRENT CLIP") && first.contains("do not guess"));
        let again = material.question(&video, &parts, "cut", "shorter", "English");
        assert!(again.contains("0.00 to 2.00 = 61.00 to 63.00") && again.contains("<message>shorter</message>"));
        assert!(!again.contains("They added"));
    }

    #[test]
    fn key_words_alone_do_not_make_another_cut() {
        let cut = |size: Value, word: &str| CutNarration {
            key_words: vec![word.into()],
            other: [("caption_size".to_owned(), size)].into_iter().collect(),
            ..CutNarration::default()
        };
        assert!(is_same_cut(Some(&cut(json!(1), "a")), Some(&cut(json!(1.0), "b"))));
        assert!(!is_same_cut(Some(&cut(json!(1), "a")), Some(&cut(json!(1.2), "a"))));
    }
}
