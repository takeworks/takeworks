//! Records sentences: a few takes of each, and the recognizer picks the clearest.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use futures_util::{StreamExt, stream::FuturesUnordered};
use serde_json::{Map, Value, json};
use sha1::{Digest, Sha1};
use takeworks_cut::plain;
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_speech::Recognizer;

use crate::{
    ElevenLabs, Engine, Error, LocalVoice, Packs, Result, Spoken,
    eleven::{MODEL, STABILITY},
    packs::save,
    score::score,
    work::busy,
};

/// Below this score a sentence gets more takes.
const GOOD: f64 = 0.93;
/// Listening to one take for longer than this means the computer is slow at it.
const SLOW: Duration = Duration::from_secs(10);
/// Sentences ElevenLabs reads side by side.
const AT_ONCE: usize = 3;
/// How long the voices of this computer may take for all sentences.
const PATIENCE: Duration = Duration::from_secs(900);
/// Silence put before a recording, because the recognizer cuts off words at the very start.
const LEAD: f64 = 0.3;

/// Who reads, and what.
#[derive(Clone)]
pub struct Reading {
    /// The sentences.
    pub sentences: Vec<String>,
    /// `vi` or `en`.
    pub language: &'static str,
    /// How to say names the Vietnamese voice may not know.
    pub pronunciation: Vec<(String, String)>,
    /// The voice.
    pub voice: ReadBy,
}

/// The voice that reads.
#[derive(Clone)]
pub enum ReadBy {
    /// One of this computer.
    Local(LocalVoice),
    /// One of ElevenLabs. It spends credits.
    ElevenLabs {
        /// Its id.
        voice: String,
        /// The key of the user's account.
        key: String,
    },
}

/// The key is a secret, so it is never written.
impl std::fmt::Debug for Reading {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut shown = f.debug_struct("Reading");
        shown.field("sentences", &self.sentences.len()).field("language", &self.language).finish_non_exhaustive()
    }
}

/// Records sentences.
#[derive(Debug, Clone)]
pub struct Narrator {
    /// Hears what was recorded.
    pub recognizer: Recognizer,
    /// The installed voices.
    pub packs: Arc<Packs>,
    /// The program `takeworks-voice`.
    pub program: PathBuf,
    /// Reads for credits.
    pub eleven: ElevenLabs,
}

/// Words with the seconds they start and end.
type Heard = Vec<(String, f64, f64)>;

impl Reading {
    /// The folder of the recordings in the folder of a video.
    pub fn folder(&self) -> &'static str {
        if matches!(self.voice, ReadBy::Local(_)) { "voice" } else { "voice-11labs" }
    }

    /// What the voice is given to read.
    fn spoken(&self, sentence: &str) -> String {
        let ReadBy::Local(LocalVoice { engine: Engine::Vietnamese, .. }) = self.voice else {
            return sentence.to_owned();
        };
        self.pronunciation.iter().fold(sentence.to_owned(), |text, (name, said)| text.replace(name, said))
    }

    /// The name of a recording. It changes with the text, the language and the voice, so an unchanged sentence is never
    /// recorded twice.
    fn code(&self, sentence: &str) -> String {
        let (model, voice) = match &self.voice {
            ReadBy::Local(voice) => (String::new(), voice.code()),
            ReadBy::ElevenLabs { voice, .. } => (format!("{MODEL}|{STABILITY}|"), voice.clone()),
        };
        let language = if self.language == "vi" { String::new() } else { format!("{}|", self.language) };
        let whole = Sha1::digest(format!("{model}{language}{voice}|{}", self.spoken(sentence)));
        whole.iter().take(6).map(|byte| format!("{byte:02x}")).collect()
    }

    fn score(&self, sentence: &str, heard: &Heard) -> (f64, Vec<String>) {
        let words: Vec<String> = heard.iter().map(|word| word.0.clone()).collect();
        score(sentence, &words, self.language == "vi")
    }
}

/// The recordings of a video. Entries of older versions keep every field they have.
struct Takes {
    folder: PathBuf,
    all: Map<String, Value>,
}

impl Takes {
    fn open(folder: PathBuf) -> Result<Self> {
        fs::create_dir_all(&folder)?;
        let all = match fs::read(folder.join("takes.json")) {
            Ok(saved) => serde_json::from_slice(&saved).map_err(std::io::Error::other)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Map::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Self { folder, all })
    }

    fn sound(&self, code: &str) -> PathBuf {
        self.folder.join(format!("{code}.wav"))
    }

    fn points(&self, code: &str) -> Option<f64> {
        self.all.get(code)?["score"].as_f64()
    }

    fn save(&self) -> Result<()> {
        Ok(save(&self.folder.join("takes.json"), &serde_json::to_vec(&self.all).map_err(std::io::Error::other)?)?)
    }
}

/// A sentence that has no recording yet.
type New = (String, String);

impl Narrator {
    /// Records the sentences that have no recording yet into the folder of a video. Dropping the future stops it.
    pub async fn record(&self, video: &Path, reading: Reading) -> Result<()> {
        let mut takes = Takes::open(video.join(reading.folder()))?;
        let codes: Vec<String> = reading.sentences.iter().map(|sentence| reading.code(sentence)).collect();
        let mut seen = HashSet::new();
        let lines = codes.iter().zip(&reading.sentences);
        let new = lines.filter(|(code, _)| !takes.all.contains_key(*code) && seen.insert((*code).clone()));
        // a sound that is already there is the user's own voice, or a take somebody chose
        let (own, rest): (Vec<New>, Vec<New>) = new
            .map(|(code, sentence)| (code.clone(), sentence.clone()))
            .partition(|(code, _)| takes.sound(code).is_file());

        if let ReadBy::ElevenLabs { voice, key } = &reading.voice {
            self.pay(&mut takes, &rest, &reading, voice, key).await?;
        }
        let (narrator, work, build) = (self.clone(), reading.clone(), video.join("build"));
        let listed = codes.clone();
        let takes = busy(move |stop| {
            fs::create_dir_all(&build)?;
            narrator.listen_to_own(&mut takes, &own, &work, stop)?;
            match &work.voice {
                ReadBy::Local(voice) => narrator.read(&mut takes, &rest, &work, voice, &build, stop)?,
                ReadBy::ElevenLabs { .. } => narrator.listen_to_paid(&mut takes, &listed, &work, stop)?,
            }
            Ok(takes)
        });
        takes.await?.save()?;
        save(&video.join("build/lines.json"), json!(codes).to_string().as_bytes())?;
        Ok(())
    }

    /// Lets ElevenLabs read each sentence exactly once. Every sentence is saved as soon as it is there, because it was paid.
    async fn pay(&self, takes: &mut Takes, new: &[New], reading: &Reading, voice: &str, key: &str) -> Result<()> {
        let speak = |(code, sentence): &New| {
            let (code, sentence) = (code.clone(), sentence.clone());
            async move {
                let spoken = self.eleven.speak(key, voice, &sentence, reading.language).await;
                (code, sentence, spoken)
            }
        };
        let (mut waiting, mut running, mut failed) = (new.iter(), FuturesUnordered::new(), None);
        running.extend(waiting.by_ref().take(AT_ONCE).map(speak));
        while let Some((code, sentence, spoken)) = running.next().await {
            let kept = match spoken {
                Ok(spoken) => self.keep_paid(takes, &code, &sentence, spoken).await,
                Err(e) => Err(e),
            };
            // after a failure nothing new is asked, but what is on its way is still kept
            match kept {
                Ok(()) if failed.is_none() => running.extend(waiting.next().map(speak)),
                Ok(()) => {}
                Err(e) => _ = failed.get_or_insert(e),
            }
        }
        failed.map_or(Ok(()), Err)
    }

    async fn keep_paid(&self, takes: &mut Takes, code: &str, sentence: &str, spoken: Spoken) -> Result<()> {
        let target = takes.sound(code);
        let sound = spoken.sound;
        busy(move |stop| {
            let folder = tempfile::tempdir()?;
            let given = folder.path().join("sound.mp3");
            fs::write(&given, sound)?;
            Run::ffmpeg(arguments!["-i", given, "-ar", "48000", "-ac", "1", target]).wait(stop)?;
            Ok(())
        })
        .await?;
        let take = json!({"text": sentence, "score": 0, "miss": [], "heard": spoken.words, "credits": spoken.credits});
        takes.all.insert(code.to_owned(), take);
        takes.save()
    }

    fn listen_to_own(&self, takes: &mut Takes, own: &[New], reading: &Reading, stop: &Stop) -> Result<()> {
        let sounds: Vec<PathBuf> = own.iter().map(|(code, _)| takes.sound(code)).collect();
        for ((code, sentence), heard) in own.iter().zip(self.hear(&sounds, reading.language, stop)?) {
            let (score, miss) = reading.score(sentence, &heard);
            let take = json!({"text": sentence, "score": score, "miss": miss, "heard": heard, "own": true});
            takes.all.insert(code.clone(), take);
        }
        Ok(())
    }

    /// Checks paid sentences nobody listened to yet.
    fn listen_to_paid(&self, takes: &mut Takes, codes: &[String], reading: &Reading, stop: &Stop) -> Result<()> {
        let mut seen = HashSet::new();
        let unheard = |code: &&String| takes.all.get(*code).is_some_and(|take| take.get("listen").is_none());
        let todo: Vec<&String> = codes.iter().filter(unheard).filter(|code| seen.insert(*code)).collect();
        let sounds: Vec<PathBuf> = todo.iter().map(|code| takes.sound(code)).collect();
        for (code, heard) in todo.into_iter().zip(self.hear(&sounds, reading.language, stop)?) {
            let Some(take) = takes.all.get_mut(code).and_then(Value::as_object_mut) else { continue };
            let (score, miss) = reading.score(take["text"].as_str().unwrap_or_default(), &heard);
            let words: Vec<&str> = heard.iter().map(|word| word.0.as_str()).collect();
            take.insert("listen".into(), json!(words.join(" ")));
            take.insert("score".into(), json!(score));
            take.insert("miss".into(), json!(miss));
            if take.get("heard").and_then(Value::as_array).is_none_or(Vec::is_empty) {
                take.insert("heard".into(), json!(heard));
            }
        }
        Ok(())
    }

    /// Lets a voice of this computer read, and again what was not clear.
    fn read(
        &self,
        takes: &mut Takes,
        new: &[New],
        reading: &Reading,
        voice: &LocalVoice,
        build: &Path,
        stop: &Stop,
    ) -> Result<()> {
        let folder = tempfile::Builder::new().prefix("voice-").tempdir_in(build)?;
        let (first, more) = voice.engine.takes();
        self.round(takes, new, reading, voice, (0..first, folder.path()), stop)?;
        let is_unclear = |(code, _): &&New| takes.points(code).is_none_or(|points| points < GOOD);
        let unclear: Vec<New> = new.iter().filter(is_unclear).cloned().collect();
        self.round(takes, &unclear, reading, voice, (first..first + more, folder.path()), stop)
    }

    fn round(
        &self,
        takes: &mut Takes,
        new: &[New],
        reading: &Reading,
        voice: &LocalVoice,
        (numbers, folder): (std::ops::Range<usize>, &Path),
        stop: &Stop,
    ) -> Result<()> {
        let all = new.iter().flat_map(|new| numbers.clone().map(move |number| (new, number)));
        let all: Vec<(&New, PathBuf)> =
            all.map(|(new, number)| (new, folder.join(format!("{}-{number}.wav", new.0)))).collect();
        if all.is_empty() {
            return Ok(());
        }
        let jobs = all.iter().map(|((_, sentence), file)| (reading.spoken(sentence), voice.name.clone(), file.clone()));
        self.speak(voice.engine, jobs.collect(), folder, stop)?;
        // Listening takes 25 seconds for each take on a small computer without a graphics chip it can use. So it goes one
        // take of every sentence at a time, and nobody listens for something better than perfect, or on such a computer
        // for something better than good.
        let (takes_of_each, mut enough) = (numbers.len(), 1.0);
        for number in 0..takes_of_each {
            let nth = all.iter().skip(number).step_by(takes_of_each);
            let open: Vec<_> =
                nth.filter(|((code, _), _)| takes.points(code).is_none_or(|best| best < enough)).collect();
            let sounds: Vec<PathBuf> = open.iter().map(|(_, file)| file.clone()).collect();
            let started = Instant::now();
            let heard = self.hear(&sounds, reading.language, stop)?;
            if started.elapsed() > SLOW * u32::try_from(sounds.len()).unwrap_or(u32::MAX) {
                enough = GOOD;
            }
            for (((code, sentence), file), heard) in open.into_iter().zip(heard) {
                let (score, miss) = reading.score(sentence, &heard);
                if takes.points(code).is_none_or(|best| score > best) {
                    fs::rename(file, takes.sound(code))?;
                    let take = json!({"text": sentence, "score": score, "miss": miss, "heard": heard});
                    takes.all.insert(code.clone(), take);
                }
            }
        }
        Ok(())
    }

    /// Reads each text with a voice into a file. The voice runs as its own program: its memory is free again when it ends.
    pub(crate) fn speak(
        &self,
        engine: Engine,
        jobs: Vec<(String, String, PathBuf)>,
        folder: &Path,
        stop: &Stop,
    ) -> Result<()> {
        let missing = match engine {
            Engine::English => Error::NoEnglishVoice,
            Engine::Vietnamese => Error::NoVietnameseVoice,
        };
        let installed = self.packs.voice(engine.item()).ok_or(missing)?;
        let count = engine.at_once().min(jobs.len());
        let mut runs = Vec::new();
        for part in 0..count {
            let list = folder.join(format!("job-{part}.json"));
            let jobs: Vec<_> = jobs.iter().skip(part).step_by(count).collect();
            fs::write(&list, serde_json::to_vec(&jobs).map_err(std::io::Error::other)?)?;
            let words = arguments![engine.name(), &installed.models, &installed.language, list];
            runs.push(Run::new(&self.program, words).patience(PATIENCE));
        }
        let results: Vec<_> = std::thread::scope(|scope| {
            let running: Vec<_> = runs.into_iter().map(|run| scope.spawn(|| run.wait(stop))).collect();
            running.into_iter().map(|run| run.join()).collect()
        });
        for result in results {
            match result {
                Ok(Ok(_)) => {}
                Ok(Err(ProgramError::Failed { reason, .. })) => return Err(Error::VoiceFailed(reason)),
                Ok(Err(ProgramError::TooSlow(_))) => return Err(Error::VoiceTooSlow),
                Ok(Err(e)) => return Err(e.into()),
                Err(_) => return Err(Error::VoiceFailed("it ended unexpectedly".into())),
            }
        }
        Ok(())
    }

    /// The words the recognizer hears in each file.
    fn hear(&self, files: &[PathBuf], language: &str, stop: &Stop) -> Result<Vec<Heard>> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        if !self.recognizer.is_ready() {
            return Err(Error::NotHearing);
        }
        let folder = tempfile::tempdir()?;
        let ready: Vec<PathBuf> = (0..files.len()).map(|at| folder.path().join(format!("{at}.wav"))).collect();
        for (file, ready) in files.iter().zip(&ready) {
            let pad = format!("adelay={}:all=1,apad=pad_dur=0.5", LEAD * 1000.0);
            Run::ffmpeg(arguments!["-i", file, "-af", pad, "-ar", "16000", "-ac", "1", ready]).wait(stop)?;
        }
        let heard = self.recognizer.words_in_each(&ready, language, stop)?;
        let second = |time: f64| ((time - LEAD).max(0.0) * 1000.0).round() / 1000.0;
        let words = heard.into_iter().map(|phrases| {
            let words = phrases.into_iter().filter(|phrase| !plain(&phrase.text).is_empty());
            words.map(|word| (word.text, second(word.start), second(word.end))).collect()
        });
        Ok(words.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/takes.json")).unwrap()
    }

    #[test]
    fn recordings_have_the_names_python_gave_them() {
        for case in expected()["codes"].as_array().unwrap() {
            let voice = case["voice"].as_str().unwrap();
            let voice = match case["engine"].as_str() {
                Some("elevenlabs") => ReadBy::ElevenLabs { voice: voice.into(), key: String::new() },
                Some(_) => ReadBy::Local(LocalVoice::parse(voice).unwrap()),
                None => ReadBy::Local(LocalVoice::narrator()),
            };
            let reading = Reading {
                sentences: Vec::new(),
                language: if case["lang"] == "vi" { "vi" } else { "en" },
                pronunciation: serde_json::from_value(case["say"].clone()).unwrap(),
                voice,
            };
            assert_eq!(reading.code(case["text"].as_str().unwrap()), case["code"], "{case}");
        }
    }

    #[test]
    fn the_key_is_never_shown() {
        let voice = ReadBy::ElevenLabs { voice: "abc".into(), key: "secret".into() };
        let reading = Reading { sentences: vec![], language: "vi", pronunciation: vec![], voice };
        assert!(!format!("{reading:?}").contains("secret"));
    }
}
