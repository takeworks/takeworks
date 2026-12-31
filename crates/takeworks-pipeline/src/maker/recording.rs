//! A video with the user's own voice: hears the recording, puts misheard words right, and takes out stumbles and
//! silences. The voice itself is never changed.

use std::{fmt::Write, fs, path::PathBuf, time::Duration};

use serde_json::{Map, Value, json};
use takeworks_cut::{Word, cut_recording, plain};
use takeworks_programs::{Run, arguments};
use takeworks_sound::Wav;
use takeworks_speech::Heard;
use takeworks_video::{Language, Sentence, cut_title};

use super::{Maker, voice::read_json, write_json};
use crate::{Error, Result, text::cut, work::busy};

/// The recorder adds this much silence, so that the first word is not missed.
const LEAD: f64 = 0.3;

/// A sentence of the recording: its first and last word, and how it is written.
type Passage = (usize, usize, String);

impl Maker {
    /// Hears every word of the recording, twice.
    pub(super) async fn hear_recording(&self) -> Result<()> {
        let folder = self.production.folder();
        let build = folder.join("build");
        fs::create_dir_all(&build)?;
        self.production.step("Cleaning the audio");
        let source = recording(&folder)?;
        let work = build.clone();
        let seconds = busy(move |stop| {
            let clean = work.join("clean.wav");
            let filter = "highpass=f=75,afftdn=nr=10:nf=-45,loudnorm=I=-18:TP=-2:LRA=9";
            let words = arguments!["-i", source, "-map", "0:a:0", "-ac", "1", "-af", filter, "-ar", "48000", &clean];
            Run::ffmpeg(words).patience(Duration::from_secs(300)).wait(stop).map_err(|e| match e {
                takeworks_programs::Error::Failed { reason, .. } => Error::NoVoice(reason),
                other => other.into(),
            })?;
            let words =
                arguments!["-i", &clean, "-ar", "16000", "-af", "adelay=300,apad=pad_dur=0.5", work.join("heard.wav")];
            Run::ffmpeg(words).wait(stop)?;
            let sound = Wav::read(&clean)?;
            Ok(sound.samples.len() as f64 / f64::from(sound.rate))
        })
        .await?;
        if !(3.0..600.0).contains(&seconds) {
            return Err(Error::Refused("The recording must be 3 seconds to 10 minutes long"));
        }

        self.production.step("Transcribing");
        let (recognizer, sound) = (self.desk.recognizer.clone(), build.join("heard.wav"));
        let Heard { language, words } = {
            let (recognizer, sound) = (recognizer.clone(), sound.clone());
            busy(move |stop| recognizer.listen(&sound, "auto", stop).map_err(not_heard)).await?
        };
        let time = |second: f64| rounded((second - LEAD).max(0.0).min(seconds));
        let words: Vec<Word> = words
            .into_iter()
            .filter(|word| !plain(&word.text).is_empty())
            .map(|word| Word(word.text, time(word.start), time(word.end), 0))
            .collect();
        let Some(language) = language.filter(|_| words.len() >= 5) else {
            return Err(Error::Refused("No speech found in the recording"));
        };
        // everything but Vietnamese is made like an English video
        let is_vietnamese = language == "vi";
        self.production.step("Transcribing again to compare");
        let text = busy(move |stop| recognizer.second_opinion(&sound, &language, stop).map_err(not_heard)).await?;
        fs::write(build.join("heard-again.txt"), text)?;
        write_json(&build.join("words.json"), &words)?;
        self.production.change(|video| {
            video.language = Some(if is_vietnamese { "vi" } else { "en" }.to_owned());
            video.other.insert("source_duration".into(), json!((seconds * 10.0).round() / 10.0));
        });
        Ok(())
    }

    /// Splits what was heard into sentences, without the stumbles.
    pub(super) async fn split_recording(&self) -> Result<()> {
        let build = self.production.folder().join("build");
        let words: Vec<Word> = read_json(&build.join("words.json"))?;
        let second = fs::read_to_string(build.join("heard-again.txt"))?;
        self.production.step("Fixing misheard words and finding slips");
        let (script, language) = self.production.read(|video| (video.source_script.clone(), video.language()));
        let prompt = question(&words, second.trim(), &script, language);
        let answer = self.review_with("high", "2-hear", &prompt).await?;
        let passages = passages(&answer, words.len());
        if passages.is_empty() {
            return Err(Error::Refused("Could not split the recording into lines. Try again"));
        }
        let left_out = left_out(&words, &passages);
        self.production.change(|video| {
            let said = |name: &str| answer.get(name).and_then(Value::as_str).filter(|text| !text.is_empty());
            if !video.voice_swapped {
                video.name = cut_title(said("headline").unwrap_or(&video.name), 60);
            }
            video.topic = Some(cut(said("topic").unwrap_or(&video.name), 300));
            video.passages = passages.iter().map(|&(from, to, _)| (from, to)).collect();
            video.script = passages.into_iter().map(|(_, _, text)| text).collect();
            video.other.insert("pack".into(), json!(left_out));
        });
        Ok(())
    }

    /// Cuts the recording to its sentences and mixes music under it.
    pub(super) async fn clean_recording(&self) -> Result<()> {
        self.production.step("Cutting slips and silences");
        let folder = self.production.folder();
        let mut settings = self.music_settings().await?;
        let tail = settings.get("tail").and_then(Value::as_f64).unwrap_or(0.9);
        let video = self.video();
        let passages: Vec<Passage> =
            video.passages.iter().zip(&video.script).map(|(&(from, to), text)| (from, to, text.clone())).collect();
        let build = folder.join("build");
        let cut = busy(move |_| {
            let words: Vec<Word> = read_json(&build.join("words.json"))?;
            let sound = Wav::read(&build.join("clean.wav"))?;
            let nothing_left = Error::Refused("Could not split the recording into lines. Try again");
            let cut = cut_recording(&sound.samples, &words, &passages, tail).ok_or(nothing_left)?;
            Wav::write(&build.join("voice.wav"), 1, &cut.samples)?;
            Ok(cut)
        })
        .await?;
        let (duration, sentences) = (cut.duration, cut.sentences);
        settings.extend([
            ("pack".to_owned(), json!("story")),
            ("title".to_owned(), json!(video.name)),
            ("scenes".to_owned(), json!([])),
        ]);
        write_json(&folder.join("video.json"), &settings)?;
        write_json(&folder.join("build/data.json"), &json!({"duration": duration, "timeline": moods(&sentences)}))?;
        self.production.change(|video| {
            (video.duration, video.sentences, video.recheck) = (duration, sentences, Vec::new());
        });
        self.production.step("Mixing music under the voice");
        self.mix().await?;
        self.prepare_page().await
    }
}

/// The file the user recorded.
fn recording(folder: &std::path::Path) -> Result<PathBuf> {
    let mut files = fs::read_dir(folder)?.flatten().map(|file| file.path());
    let is_recording = |file: &PathBuf| file.file_stem().is_some_and(|name| name == "recording");
    files.find(is_recording).ok_or(Error::Refused("No speech found in the recording"))
}

fn not_heard(e: takeworks_programs::Error) -> Error {
    match e {
        takeworks_programs::Error::Failed { reason, .. } => Error::NotHeard(reason),
        takeworks_programs::Error::NotStarted { reason, .. } => Error::NotHeard(reason.to_string()),
        other => other.into(),
    }
}

fn rounded(second: f64) -> f64 {
    super::rounded(second, 2)
}

/// The music follows the sentences.
fn moods(sentences: &[Sentence]) -> Vec<Value> {
    sentences.iter().map(|sentence| json!({"start": sentence.start, "soft": true, "mood": "calm"})).collect()
}

/// The sentences of an answer, in order. Those that overlap or lie outside are left out.
fn passages(answer: &Map<String, Value>, count: usize) -> Vec<Passage> {
    let mut all: Vec<Passage> = Vec::new();
    for sentence in answer.get("sentence").and_then(Value::as_array).into_iter().flatten() {
        let place = |name: &str| sentence[name].as_u64().map(|n| n as usize);
        let (Some(from), Some(to), Some(text)) = (place("started"), place("until"), sentence["wording"].as_str())
        else {
            continue;
        };
        let (to, free) = (to.min(count.saturating_sub(1)), all.last().map_or(0, |(_, to, _)| to + 1));
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() && free <= from && from <= to {
            all.push((from, to, text));
        }
    }
    all
}

/// What was said but is in no sentence, one text for each place.
fn left_out(words: &[Word], passages: &[Passage]) -> Vec<String> {
    let (mut texts, mut next) = (Vec::new(), 0);
    let ends = passages.iter().map(|&(from, to, _)| (from, to + 1)).chain([(words.len(), words.len())]);
    for (from, after) in ends {
        let between = words.get(next..from).unwrap_or_default();
        if !between.is_empty() {
            texts.push(between.iter().map(|word| word.0.as_str()).collect::<Vec<_>>().join(" "));
        }
        next = after;
    }
    texts
}

/// What a language needs to be put right.
struct About {
    speaker: &'static str,
    spoken: &'static str,
    misheard: &'static str,
    again: &'static str,
    manner: &'static str,
    fillers: &'static str,
    count: &'static str,
    invented: &'static str,
}

impl About {
    fn of(language: Language) -> Self {
        if language.is_english() {
            Self {
                speaker: "somebody",
                spoken: "the language they speak, which is English unless the words show another",
                misheard: r#"words that sound alike, for example "whether" for "weather""#,
                again: r#""it was only a lie, it was only a goodbye""#,
                manner: "contractions, well, you know",
                fillers: "uh, um",
                count: "three, two, one",
                invented: r#""please subscribe" or "thanks for watching""#,
            }
        } else {
            Self {
                speaker: "a Vietnamese speaker",
                spoken: "Vietnamese",
                misheard: r#"wrong tone marks or consonants, for example "vỏ lớp" for "vỏ lốp""#,
                again: r#""hay chỉ là lời nói dối, hay chỉ là lời tạm biệt""#,
                manner: "mình, thì, mà",
                fillers: "ờ, ừm",
                count: "ba, hai, một",
                invented: r#""hãy đăng ký kênh" or "cảm ơn các bạn đã theo dõi""#,
            }
        }
    }
}

fn question(words: &[Word], second: &str, script: &[String], language: Language) -> String {
    let mut numbered = String::new();
    for (i, word) in words.iter().enumerate() {
        let _ = write!(numbered, "{}{i}:{}", if i > 0 { " " } else { "" }, word.0);
    }
    let About { speaker, spoken, misheard, again, manner, fillers, count, invented } = About::of(language);
    // people read along with a script: with it proper names are guessed right
    let script = if script.is_empty() {
        String::new()
    } else {
        format!(
            "\nTHE SCRIPT this person read along with. Use it to get PROPER NAMES and misheard words right. They may word it differently, add or leave out points: then write what they SAID and do not pull it back to the script. Only when they say a wrong phrase by accident and at once repeat it the way the script has it ({again}), leave the wrong phrase out of every sentence, even in the middle of one:\n{}\n",
            script.join("\n")
        )
    };
    format!(
        r#"This is what {speaker} recorded for a short video. Speech recognition may have written WRONG words ({misheard}). Write down exactly what the person said, in {spoken}.

FIRST LISTEN, every word has its number:
{numbered}

SECOND LISTEN:
{second}
{script}
What to do
- Split it into sentences that are each a complete thought, at most 130 characters. Give the numbers of the first and last word of each sentence in the FIRST LISTEN.
- Correct misheard words by the meaning of the whole talk and by similar sound. Do NOT improve the style, add or drop points; keep the everyday way of speaking ({manner}). Add punctuation.
- Leave stumbles that are said again and filler sounds ({fillers}) out of every sentence: the app cuts them. When something is said again, keep the later one. When you are not sure it is a stumble, keep it.
- Also leave out: counting in before speaking ({count}), and sentences the recognition made up in silence, usually at the end, such as {invented} that have nothing to do with the talk.
- The sentences are in order and do not overlap.
JSON: {{"headline": "name of the video in {spoken}, under 45 characters", "topic": "one sentence in {spoken}: the question the video answers", "sentence": [{{"started": 0, "until": 9, "wording": "..."}}]}}"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentences_that_overlap_are_left_out() {
        let answer = json!({"sentence": [
            {"started": 1, "until": 2, "wording": " Trà  có từ lâu. "},
            {"started": 2, "until": 3, "wording": "chồng lên"},
            {"started": 4, "until": 99, "wording": "Hết."},
            {"started": "x", "until": 5, "wording": "hỏng"},
        ]});
        let found = passages(answer.as_object().unwrap(), 6);
        assert_eq!(found, [(1, 2, "Trà có từ lâu.".to_owned()), (4, 5, "Hết.".to_owned())]);

        let words: Vec<Word> = ["a", "b", "c", "d", "e", "f"].map(|text| Word(text.into(), 0.0, 0.0, 0)).into();
        assert_eq!(left_out(&words, &found), ["a", "d"]);
        assert_eq!(left_out(&words, &[(0, 3, String::new())]), ["e f"]);
    }

    #[test]
    fn the_script_is_only_there_when_there_is_one() {
        let words = [Word("Trà".into(), 0.0, 1.0, 0), Word("ngon".into(), 1.0, 2.0, 0)];
        assert!(question(&words, "Trà ngon", &[], Language::Vietnamese).contains("0:Trà 1:ngon\n"));
        assert!(!question(&words, "", &[], Language::Vietnamese).contains("THE SCRIPT"));
        assert!(question(&words, "", &["Trà rất ngon.".into()], Language::Vietnamese).contains("THE SCRIPT"));
    }
}
