//! The small models. They hear English and Vietnamese, faster than speech on any computer, and tell which of many
//! languages is spoken. They run inside the app, with tinyasr.

use std::{
    fs,
    io::{self, Read},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
};

use takeworks_programs::{Error, Stop};
use takeworks_sound::Wav;
use tinyasr::{Files, Models, Transcription, lid};

use crate::Phrase;

/// The files, as the app downloads them.
const VIETNAMESE: &str = "vi.tzf.gz";
const ENGLISH: &str = "en-ru-uk.tzf.gz";
const VOICE: &str = "silero_vad.onnx.gz";
const LANGUAGES: &str = "tinylid.bin.gz";
/// More threads than this do not make it faster.
const THREADS: usize = 4;
/// The language is known after this much speech, which is found in the first minute.
const FIRST_MINUTE: usize = 60 * tinyasr::SAMPLE_RATE as usize;

/// How many guesses it follows at once.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Care {
    /// Several.
    Usual,
    /// One. It mishears other words than the usual way, which helps to compare.
    Quick,
}

/// The folder with the small models.
#[derive(Debug, Clone)]
pub(crate) struct Small(PathBuf);

impl Small {
    /// `None` until all of them are in the folder.
    pub fn in_folder(folder: &Path) -> Option<Self> {
        let is_here = |name: &str| folder.join(name).is_file();
        [VIETNAMESE, ENGLISH, VOICE, LANGUAGES].into_iter().all(is_here).then(|| Self(folder.to_owned()))
    }

    /// Whether it hears this language.
    pub fn knows(language: &str) -> bool {
        matches!(language, "en" | "vi")
    }

    /// The code of the language that is spoken. `None` when nobody speaks.
    pub fn language(&self, sound: &Path) -> Result<Option<String>, Error> {
        let samples = samples(sound)?;
        guarded(|| {
            let mut model = lid::Model::from_bytes(&self.open(LANGUAGES)?).map_err(broken)?;
            model.set_vad(&self.open(VOICE)?).map_err(broken)?;
            let codes: Vec<&str> = model.languages().iter().map(String::as_str).collect();
            Ok(model.detect(&samples[..samples.len().min(FIRST_MINUTE)], &codes).map(|(code, _)| code))
        })
    }

    /// Every word of each sound file, with 16000 samples a second. They are all in one language that it [knows](Self::knows).
    pub fn words(
        &self,
        sounds: &[PathBuf],
        language: &str,
        care: Care,
        stop: &Stop,
    ) -> Result<Vec<Vec<Phrase>>, Error> {
        let model = if language == "vi" { VIETNAMESE } else { ENGLISH };
        guarded(|| {
            let (heard_with, voice) = (self.open(model)?, self.open(VOICE)?);
            let mut models = Models::load(Files { asr: &heard_with, vad: &voice }).map_err(broken)?;
            drop(heard_with);
            models.set_threads(std::thread::available_parallelism().map_or(1, |count| count.get().min(THREADS)));
            sounds.iter().map(|sound| hear(&models, &samples(sound)?, language, care, stop)).collect()
        })
    }

    fn open(&self, name: &str) -> Result<Vec<u8>, Error> {
        let packed = fs::read(self.0.join(name)).map_err(not_started)?;
        let mut content = Vec::new();
        flate2::read::GzDecoder::new(&packed[..]).read_to_end(&mut content).map_err(not_started)?;
        Ok(content)
    }
}

fn hear(models: &Models, samples: &[f32], language: &str, care: Care, stop: &Stop) -> Result<Vec<Phrase>, Error> {
    let beam = match care {
        Care::Usual => tinyasr::DEFAULT_BEAM,
        Care::Quick => 1,
    };
    let mut listening = Transcription::new(models, language, beam).map_err(broken)?;
    listening.push(samples);
    listening.finish();
    let mut words: Vec<Phrase> = Vec::new();
    loop {
        // a piece is at most 20 seconds of sound
        stop.check()?;
        let Some(piece) = listening.next() else { return Ok(words) };
        for word in piece {
            let (text, end) = (word.text.trim(), f64::from(word.end));
            match words.last_mut() {
                Some(last) if word.join => {
                    last.text += text;
                    last.end = end;
                }
                _ if text.is_empty() => {}
                _ => words.push(Phrase { start: f64::from(word.start), end, text: text.to_owned() }),
            }
        }
    }
}

fn samples(sound: &Path) -> Result<Vec<f32>, Error> {
    let sound = Wav::read(sound).map_err(|e| not_started(io::Error::other(e)))?;
    if sound.rate != tinyasr::SAMPLE_RATE {
        return Err(broken(format!("the sound has {} samples a second", sound.rate)));
    }
    Ok(sound.mono().into_iter().map(|sample| sample as f32).collect())
}

/// A fault in the models must not end the app.
fn guarded<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(broken("it ended unexpectedly")))
}

fn broken(reason: impl Into<String>) -> Error {
    not_started(io::Error::other(reason.into()))
}

fn not_started(reason: io::Error) -> Error {
    Error::NotStarted { program: "tinyasr".into(), reason }
}
