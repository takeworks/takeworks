//! Turns speech into text on this computer, with the model that hears it best.

use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

use takeworks_programs::{Error, Run, Stop, arguments};

use crate::{
    large::Large,
    small::{Care, Small},
};

/// A phrase ends at a pause of this many seconds.
const PAUSE: f64 = 0.7;
/// A phrase has at most this many words.
const LONGEST: usize = 24;

/// A few words said in a row.
#[derive(Debug, Clone, PartialEq)]
pub struct Phrase {
    /// The second it starts.
    pub start: f64,
    /// The second it ends.
    pub end: f64,
    /// The words.
    pub text: String,
}

/// What was said, and in which language.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Heard {
    /// The code of the language, such as `vi`. `None` when nobody speaks.
    pub language: Option<String>,
    /// Every single word.
    pub words: Vec<Phrase>,
}

/// Hears speech, once a model is installed. The small models are better at Vietnamese and the large one at English,
/// but without a graphics chip the large one is slower than speech. Then it only hears other languages.
#[derive(Debug, Clone)]
pub struct Recognizer {
    folders: Vec<PathBuf>,
}

/// The model for one language.
#[derive(Debug)]
enum Ear {
    Small(Small),
    Large(Large),
}

/// Which models there are.
#[derive(Debug)]
struct Ears {
    small: Option<Small>,
    large: Option<Large>,
}

impl Recognizer {
    /// Whether the large model hears English here. Elsewhere it is only for other languages.
    pub const HEARS_ENGLISH_LARGE: bool = Large::IS_FAST;

    /// Looks for models in these folders.
    pub fn new(folders: impl IntoIterator<Item = PathBuf>) -> Self {
        Self { folders: folders.into_iter().collect() }
    }

    /// Whether it can hear.
    pub fn is_ready(&self) -> bool {
        let Ears { small, large } = self.ears();
        small.is_some() || large.is_some()
    }

    fn ears(&self) -> Ears {
        Ears {
            small: self.folders.iter().find_map(|folder| Small::in_folder(folder)),
            large: self.folders.iter().find_map(|folder| Large::in_folder(folder)),
        }
    }

    /// Every word in a sound file with 16000 samples a second, and the language. `language` is a code such as `vi`, or
    /// `auto`.
    pub fn listen(&self, sound: &Path, language: &str, stop: &Stop) -> Result<Heard, Error> {
        let ears = self.ears();
        let Some(language) = ears.language(sound, language)? else { return Ok(Heard::default()) };
        match ears.choose(&language)? {
            Ear::Small(small) => {
                let mut words = small.words(&[sound.to_owned()], &language, Care::Usual, stop)?;
                Ok(Heard { language: Some(language), words: words.pop().unwrap_or_default() })
            }
            Ear::Large(large) => large.words(sound, &language, stop),
        }
    }

    /// The words of [`Self::listen`].
    pub fn words(&self, sound: &Path, language: &str, stop: &Stop) -> Result<Vec<Phrase>, Error> {
        Ok(self.listen(sound, language, stop)?.words)
    }

    /// Like [`Self::words`] for several files in one language. The model is opened only once. Other files may be left
    /// next to each sound.
    pub fn words_in_each(&self, sounds: &[PathBuf], language: &str, stop: &Stop) -> Result<Vec<Vec<Phrase>>, Error> {
        match self.ears().choose(language)? {
            Ear::Small(small) => small.words(sounds, language, Care::Usual, stop),
            Ear::Large(large) => large.words_in_each(sounds, language, stop),
        }
    }

    /// The whole text of a sound file, heard in another way than [`Self::listen`] does, to compare the two.
    pub fn second_opinion(&self, sound: &Path, language: &str, stop: &Stop) -> Result<String, Error> {
        let Ears { small, large } = self.ears();
        let small = small.filter(|_| Small::knows(language));
        match (small, large) {
            // the small models heard it first
            (Some(_), Some(large)) if Large::IS_FAST && language == "vi" => large.text(sound, language, stop),
            (Some(small), _) => {
                let words = small.words(&[sound.to_owned()], language, Care::Quick, stop)?;
                let words: Vec<String> = words.into_iter().flatten().map(|word| word.text).collect();
                Ok(words.join(" "))
            }
            (None, Some(large)) => large.text(sound, language, stop),
            (None, None) => Err(not_installed()),
        }
    }

    /// Everything said in the first `seconds` of a file with sound, in whatever language it is. `None` when no model
    /// hears it or the file has no sound.
    pub fn phrases(&self, source: &Path, seconds: f64, stop: &Stop) -> Result<Option<Vec<Phrase>>, Error> {
        if !self.is_ready() {
            return Ok(None);
        }
        let folder = tempfile::tempdir().map_err(not_started)?;
        let sound = folder.path().join("sound.wav");
        let mut convert = arguments!["-t", seconds.to_string(), "-i", source, "-map", "0:a:0"];
        convert.extend(arguments!["-ar", "16000", "-ac", "1", &sound]);
        let converted = Run::ffmpeg(convert).patience(Duration::from_secs(120)).wait(stop);
        match converted.and_then(|_| self.words(&sound, "auto", stop)) {
            Err(Error::Stopped) => Err(Error::Stopped),
            Err(_) => Ok(None),
            Ok(words) => Ok(Some(joined(words))),
        }
    }
}

impl Ears {
    /// The language to listen for. `None` when nobody speaks.
    fn language(&self, sound: &Path, asked: &str) -> Result<Option<String>, Error> {
        match &self.small {
            Some(small) if asked == "auto" => small.language(sound),
            _ => Ok(Some(asked.to_owned())),
        }
    }

    fn choose(self, language: &str) -> Result<Ear, Error> {
        let small = self.small.filter(|_| Small::knows(language));
        match (small, self.large) {
            (Some(_), Some(large)) if Large::IS_FAST && language != "vi" => Ok(Ear::Large(large)),
            (Some(small), _) => Ok(Ear::Small(small)),
            (None, Some(large)) => Ok(Ear::Large(large)),
            (None, None) => Err(not_installed()),
        }
    }
}

/// Puts words together that are said in one go.
fn joined(words: Vec<Phrase>) -> Vec<Phrase> {
    let mut phrases: Vec<Phrase> = Vec::new();
    let mut count = 0;
    for word in words {
        match phrases.last_mut() {
            Some(last)
                if count < LONGEST && word.start - last.end < PAUSE && !last.text.ends_with(['.', '?', '!', '…']) =>
            {
                last.text = format!("{} {}", last.text, word.text);
                last.end = word.end;
                count += 1;
            }
            _ => {
                phrases.push(word);
                count = 1;
            }
        }
    }
    phrases
}

fn not_installed() -> Error {
    not_started(io::Error::other("this language needs the larger listening model. Install it in Settings"))
}

fn not_started(reason: io::Error) -> Error {
    Error::NotStarted { program: "listening".into(), reason }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(start: f64, end: f64, text: &str) -> Phrase {
        Phrase { start, end, text: text.into() }
    }

    #[test]
    fn without_a_model_nothing_is_heard() {
        let recognizer = Recognizer::new([PathBuf::from("no-such-folder")]);
        assert!(!recognizer.is_ready());
        assert!(matches!(recognizer.phrases(Path::new("a.mp4"), 1.0, &Stop::default()), Ok(None)));
        assert!(recognizer.listen(Path::new("a.wav"), "en", &Stop::default()).is_err());
    }

    #[test]
    fn a_phrase_ends_with_its_sentence_or_at_a_pause() {
        let said = [word(0.0, 0.3, "Tea"), word(0.3, 0.6, "is"), word(0.6, 1.0, "hot."), word(1.1, 1.4, "Drink")];
        let phrases = joined(said.into_iter().chain([word(3.0, 3.2, "it")]).collect());
        assert_eq!(phrases, [word(0.0, 1.0, "Tea is hot."), word(1.1, 1.4, "Drink"), word(3.0, 3.2, "it")]);
    }

    #[test]
    fn each_language_goes_to_the_model_that_hears_it_best() {
        let folder = tempfile::tempdir().unwrap();
        let recognizer = Recognizer::new([folder.path().to_owned()]);
        let put = |name: &str| std::fs::write(folder.path().join(name), "").unwrap();
        let is_small = |language: &str| recognizer.ears().choose(language).map(|ear| matches!(ear, Ear::Small(_)));

        for name in ["vi.tzf.gz", "en-ru-uk.tzf.gz", "silero_vad.onnx.gz", "tinylid.bin.gz"] {
            assert!(!recognizer.is_ready());
            put(name);
        }
        assert!(is_small("vi").unwrap() && is_small("en").unwrap() && is_small("fr").is_err());

        put("ggml-large-v3-turbo.bin");
        assert!(is_small("vi").unwrap() && !is_small("fr").unwrap());
        assert_eq!(is_small("en").unwrap(), !Large::IS_FAST);
    }
}
