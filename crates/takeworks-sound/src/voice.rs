//! Joins the recorded sentences into the voice track of a video, and finds out when each word is said.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::json;

use crate::{
    Error, RATE, Result,
    beat::{BEAT, round},
    matching::shared,
    score::Score,
    signal::{blurred, ramp},
    wav::{Wav, replace, write_mono},
};

/// Where the voice and its times are written.
const VOICE: &str = "build/voice.wav";
const TIMES: &str = "build/data.json";
/// Silence before the first sentence and after the last one.
const BEFORE: f64 = 0.3;
const AFTER: f64 = 3.2;
/// Silence between two sentences: normally, and where the second one runs on softly.
const PAUSE: f64 = 0.7;
const SOFT_PAUSE: f64 = 0.38;
/// Samples quieter than this are not speech.
const SPEECH: f64 = 0.006;
/// How loud every sentence is made.
const LEVEL: f64 = 0.085;

/// What `video.json` says about a video. The parts of it that make sound.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Settings {
    engine: Option<String>,
    scenes: Vec<Scene>,
    tail: Option<f64>,
    music_style: Option<String>,
    track: bool,
    /// Decibels. No reverb without it.
    pub reverb: Option<f64>,
    /// Music that is composed for the video.
    pub score: Option<Score>,
    /// Length asked for, in seconds, for a video nobody reads aloud.
    seconds: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Scene {
    soft: bool,
    lines: Vec<String>,
}

impl Settings {
    pub fn read(video: &Path) -> Result<Self> {
        read_json(&video.join("video.json"))
    }

    pub fn follows_beat(&self) -> bool {
        self.music_style.as_deref() == Some("beat")
    }

    pub fn has_own_song(&self) -> bool {
        self.track
    }

    pub fn silence_after(&self) -> f64 {
        self.tail.unwrap_or(AFTER)
    }
}

pub(crate) fn read_json<T: DeserializeOwned>(file: &Path) -> Result<T> {
    serde_json::from_slice(&fs::read(file)?).map_err(|e| Error::bad_file(file, e))
}

/// One recorded sentence. The recogniser says which words it heard, and when.
#[derive(Debug, Deserialize)]
struct Take {
    text: String,
    heard: Vec<(String, f64, serde_json::Value)>,
}

/// A sentence in the finished voice track. Seconds.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Voice {
    /// What is said.
    pub text: String,
    /// Where it begins.
    pub start: f64,
    /// Where it ends.
    pub end: f64,
    /// Where each word begins.
    pub words: Vec<f64>,
}

/// Rounds the way NumPy does, which decides differently on some halves than [`round`]. The times in old
/// videos were made with it.
fn short(value: f64, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (value * scale).round_ties_even() / scale
}

/// The letters and digits of a word, to compare it with another.
fn plain(word: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    word.nfc().collect::<String>().to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().filter(|word| !plain(word).is_empty()).map(str::to_owned).collect()
}

/// A sentence ready to be placed: its sound, and when each word begins in it.
struct Spoken {
    sound: Vec<f64>,
    words: Vec<f64>,
    length: f64,
}

/// Builds the voice track of the video in this folder. `is_silent`: nobody reads, so the reading time
/// is only estimated. Returns the length of the video and its sentences.
pub fn build_voice(video: &Path, is_silent: bool) -> Result<(f64, Vec<Voice>)> {
    let settings = Settings::read(video)?;
    let lines: Vec<(usize, &str)> = settings
        .scenes
        .iter()
        .enumerate()
        .flat_map(|(i, scene)| scene.lines.iter().map(move |line| (i, line.as_str())))
        .collect();
    if let Some(i) = lines.iter().position(|(_, text)| text.contains('—')) {
        return Err(Error::LongDash(i + 1));
    }
    let takes = if is_silent { Vec::new() } else { takes(video, &settings, &lines)? };

    let beat = if settings.has_own_song() {
        read_json::<crate::own_song::SongInVideo>(&video.join("music/song.json"))?.visible_beat
    } else {
        BEAT
    };
    let half = settings.follows_beat().then_some(beat / 2.0).filter(|half| *half > 0.0);
    let mut at = half.unwrap_or(BEFORE);
    let mut ready: Vec<(usize, &str, Spoken)> = Vec::with_capacity(lines.len());
    let mut gaps: Vec<f64> = Vec::with_capacity(lines.len());
    for (n, (scene, text)) in lines.iter().enumerate() {
        let sentence = match takes.get(n) {
            Some((file, take)) => recorded(file, take).map_err(|e| match e {
                None => Error::SilentTake(n + 1),
                Some(e) => e,
            })?,
            None => estimated(text),
        };
        let end = at + sentence.length;
        let gap = match lines.get(n + 1) {
            None => settings.silence_after(),
            Some((next, _)) => {
                let gap = if next == scene {
                    BEFORE
                } else if settings.scenes[*next].soft {
                    SOFT_PAUSE
                } else {
                    PAUSE
                };
                // the next sentence comes in on exactly the half beat
                let late = half.map_or(0.0, |half| (-(end + gap)).rem_euclid(half));
                gap + if half.is_some_and(|half| late < half - 0.01) { late } else { 0.0 }
            }
        };
        gaps.push(gap);
        at = end + gap;
        ready.push((*scene, *text, sentence));
    }
    // A silent video with a target length: the spare time goes into the pauses, so the sound, the page and the
    // export end at the same second. A target shorter than the reading time keeps the reading time.
    if is_silent && let Some(target) = settings.seconds.filter(|target| target.is_finite() && *target > 0.0) {
        let extra = target - at;
        if extra > 0.0 && !gaps.is_empty() {
            let share = extra / gaps.len() as f64;
            for gap in &mut gaps {
                *gap += share;
            }
        }
    }
    let mut at = half.unwrap_or(BEFORE);
    let mut track = vec![0.0; (at * RATE) as usize];
    let mut spoken = Vec::new();
    for ((scene, text, sentence), gap) in ready.into_iter().zip(gaps) {
        let end = at + sentence.length;
        track.extend(&sentence.sound);
        track.resize(track.len() + (gap * RATE) as usize, 0.0);
        spoken.push((scene, text, at, end, sentence.words.iter().map(|word| at + word).collect::<Vec<_>>()));
        at = end + gap;
    }
    let duration = short(at, 2);
    fs::create_dir_all(video.join("build"))?;
    write_mono(&video.join(VOICE), &track)?;

    let mut timeline = Vec::new();
    let mut sentences = Vec::new();
    for (i, scene) in settings.scenes.iter().enumerate() {
        let said: Vec<_> = spoken.iter().filter(|line| line.0 == i).collect();
        let Some(first) = said.first() else { continue };
        let start = if i == 0 { 0.0 } else { first.2 - if scene.soft { 0.16 } else { 0.34 } };
        let within = |time: f64| short(time - start, 3);
        let start_shown = short(start, 3);
        let mut lines = Vec::new();
        for (_, text, from, to, words) in said {
            let (from, to) = (within(*from), within(*to));
            let words: Vec<f64> = words.iter().map(|word| within(*word)).collect();
            sentences.push(Voice {
                text: (*text).to_owned(),
                start: round(start_shown + from, 2),
                end: round(start_shown + to, 2),
                words: words.iter().map(|word| round(start_shown + word, 2)).collect(),
            });
            lines.push(json!({"who": "narrator", "text": text, "a": from, "b": to, "words": words}));
        }
        timeline.push(json!({"soft": scene.soft, "start": start_shown, "lines": lines}));
    }
    let mut times = json!({"duration": duration});
    if settings.follows_beat() {
        times["pace"] = beat.into();
    }
    times["timeline"] = timeline.into();
    replace(&video.join(TIMES), takeworks_video::json::spaced(&times).as_bytes())?;
    Ok((duration, sentences))
}

/// The recording of every sentence, which has to be of the script as it is now.
fn takes(video: &Path, settings: &Settings, lines: &[(usize, &str)]) -> Result<Vec<(PathBuf, Take)>> {
    let folder = video.join(if settings.engine.as_deref() == Some("elevenlabs") { "voice-11labs" } else { "voice" });
    let mut all: HashMap<String, serde_json::Value> = read_json(&folder.join("takes.json"))?;
    let keys: Vec<String> = read_json(&video.join("build/lines.json"))?;
    if keys.len() != lines.len() {
        return Err(Error::ScriptChanged);
    }
    let mut takes = Vec::new();
    for (key, (_, text)) in keys.iter().zip(lines) {
        // the same sentence twice shares one take
        let take = all.get_mut(key).map(|take| take.clone()).ok_or(Error::ScriptChanged)?;
        let take: Take = serde_json::from_value(take).map_err(|e| Error::bad_file("takes.json", e))?;
        if take.text != *text {
            return Err(Error::ScriptChanged);
        }
        takes.push((folder.join(format!("{key}.wav")), take));
    }
    Ok(takes)
}

fn estimated(text: &str) -> Spoken {
    let length = text.chars().count() as f64 * 0.062 + 0.35;
    let count = words(text).len();
    let words = (0..count).map(|i| length * i as f64 / count as f64).collect();
    Spoken { sound: vec![0.0; (length * RATE) as usize], words, length }
}

/// Cuts the silence off a recording and makes it as loud as the others. The error is `None` when
/// there is no sound in it.
fn recorded(file: &Path, take: &Take) -> Result<Spoken, Option<Error>> {
    let wav = Wav::read(file).map_err(Some)?;
    let mut sound = wav.mono();
    if f64::from(wav.rate) != RATE {
        sound = resampled(&sound, f64::from(wav.rate) / RATE);
    }
    let squares: Vec<f64> = sound.iter().map(|s| s * s).collect();
    let level: Vec<f64> = blurred(&squares, 480).into_iter().map(|square| square.max(0.0).sqrt()).collect();
    let first = level.iter().position(|level| *level > SPEECH).ok_or(None)?;
    let last = level.iter().rposition(|level| *level > SPEECH).ok_or(None)?;
    let begin = first.saturating_sub(1900);
    let end = (last + 4000).min(sound.len());
    let (from, to) = (first as f64 / RATE, last as f64 / RATE);
    let words = word_times(&take.text, &take.heard, from, to);

    let mut cut = sound[begin..end].to_vec();
    let loud: Vec<f64> = cut
        .iter()
        .zip(&level[begin..])
        .filter(|(_, level)| **level > 0.02)
        .map(|(sample, _)| sample * sample)
        .collect();
    // a whisper has nothing that counts as loud, so it is measured as a whole
    let loud = if loud.is_empty() { cut.iter().map(|sample| sample * sample).collect() } else { loud };
    let gain = LEVEL / (loud.iter().sum::<f64>() / loud.len() as f64).sqrt();
    cut.iter_mut().for_each(|sample| *sample *= gain);
    cut.iter_mut().zip(ramp(0.0, 1.0, 500)).for_each(|(sample, gain)| *sample *= gain);
    cut.iter_mut().rev().zip(ramp(0.0, 1.0, 500)).for_each(|(sample, gain)| *sample *= gain);
    Ok(Spoken {
        words: words.into_iter().map(|word| word - begin as f64 / RATE).collect(),
        length: cut.len() as f64 / RATE,
        sound: cut,
    })
}

/// Reads a sound faster or slower, in steps of `step` samples.
fn resampled(sound: &[f64], step: f64) -> Vec<f64> {
    let count = (sound.len() as f64 / step).ceil() as usize;
    let at = |i: usize| {
        let place = i as f64 * step;
        let before = (place as usize).min(sound.len() - 1);
        let after = (before + 1).min(sound.len() - 1);
        sound[before] + (sound[after] - sound[before]) * (place - before as f64).min(1.0)
    };
    if sound.is_empty() { Vec::new() } else { (0..count).map(at).collect() }
}

/// When each word of a sentence begins. Words the recogniser heard differently share the time between
/// the nearest ones it got right, by their length.
fn word_times(text: &str, heard: &[(String, f64, serde_json::Value)], from: f64, to: f64) -> Vec<f64> {
    let written = words(text);
    let one: Vec<String> = written.iter().map(|word| plain(word)).collect();
    let other: Vec<String> = heard.iter().map(|(word, ..)| plain(word)).collect();
    let mut places = vec![0.0];
    for word in &written {
        places.push(places[places.len() - 1] + word.chars().count() as f64 + 1.0);
    }
    let mut points = vec![(0.0, from)];
    for part in shared(&one, &other) {
        for k in (0..part.length).filter(|k| part.in_first + k > 0) {
            points.push((places[part.in_first + k], heard[part.in_second + k].1));
        }
    }
    points.push((places[written.len()], to));
    let mut latest = f64::NEG_INFINITY;
    let times = places[..written.len()].iter().map(|place| {
        latest = latest.max(crate::signal::along(&points, *place).max(from).min(to));
        latest
    });
    times.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    fn silent_video(seconds: Option<f64>) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        let scenes = json!({"scenes": [{"lines": ["One.", "Two.", "Three."]}]});
        let mut video = scenes.as_object().unwrap().clone();
        if let Some(seconds) = seconds {
            video.insert("seconds".into(), json!(seconds));
        }
        fs::create_dir_all(home.path().join("build")).unwrap();
        fs::write(home.path().join("video.json"), Value::Object(video).to_string()).unwrap();
        home
    }

    #[test]
    fn a_silent_video_spreads_its_spare_time_into_the_pauses_for_a_target_length() {
        let home = silent_video(None);
        let (natural, lines) = build_voice(home.path(), true).unwrap();
        assert!(natural > 1.0 && natural < 10.0, "{natural}");
        assert_eq!(lines.len(), 3);

        let home = silent_video(Some(36.0));
        let (duration, lines) = build_voice(home.path(), true).unwrap();
        assert_eq!(duration, 36.0, "the video takes exactly the target length");
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|line| line.end <= 36.0));
        // the spare time went into the pauses, not into the lines themselves
        let spoken: f64 = lines.iter().map(|line| line.end - line.start).sum();
        let natural_spoken: f64 = {
            let home = silent_video(None);
            let (_, lines) = build_voice(home.path(), true).unwrap();
            lines.iter().map(|line| line.end - line.start).sum()
        };
        assert!((spoken - natural_spoken).abs() < 0.2, "{spoken} vs {natural_spoken}");
        let data: Value = serde_json::from_slice(&fs::read(home.path().join("build/data.json")).unwrap()).unwrap();
        assert_eq!(data["duration"], 36.0);
    }

    #[test]
    fn a_target_shorter_than_the_reading_time_keeps_the_reading_time() {
        let home = silent_video(Some(1.0));
        let (duration, _) = build_voice(home.path(), true).unwrap();
        let home = silent_video(None);
        let (natural, _) = build_voice(home.path(), true).unwrap();
        assert_eq!(duration, natural, "words are never cut off to fit a shorter target");
    }
}
