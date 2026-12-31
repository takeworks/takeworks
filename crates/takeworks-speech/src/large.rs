//! The large model. It hears about a hundred languages with `whisper-cli`, and needs a graphics chip to be fast.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use takeworks_programs::{Error, Run, Stop, arguments};

use crate::{Heard, Phrase};

/// How long it may listen to one file, or as long as the file plays when that is more.
const LISTENING: Duration = Duration::from_secs(900);
/// How long one of many short files may take.
const SENTENCE: Duration = Duration::from_secs(90);
/// File name of the model.
const MODEL: &str = "ggml-large-v3-turbo.bin";

/// The file of the large model.
#[derive(Debug, Clone)]
pub(crate) struct Large(PathBuf);

impl Large {
    /// Whether it is faster than speech here. On a Mac it uses the graphics chip, elsewhere only the processor.
    pub const IS_FAST: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

    /// `None` until it is in the folder.
    pub fn in_folder(folder: &Path) -> Option<Self> {
        Some(folder.join(MODEL)).filter(|file| file.is_file()).map(Self)
    }

    /// Every single word in a sound file with 16000 samples a second, and the language. `language` is a code such as
    /// `vi`, or `auto`.
    pub fn words(&self, sound: &Path, language: &str, stop: &Stop) -> Result<Heard, Error> {
        let folder = tempfile::tempdir().map_err(not_started)?;
        let result = folder.path().join("words");
        let mut listen = self.listening(sound, language);
        listen.extend(arguments!["-ml", "1", "-sow", "-oj", "-nfa", "-dtw", "large.v3.turbo", "-of", &result]);
        // two bytes for each of 16000 samples a second
        let playing = Duration::from_secs(fs::metadata(sound).map_or(0, |about| about.len()) / 32_000);
        Run::new("whisper-cli", listen).patience(LISTENING.max(playing)).wait(stop)?;
        let written = fs::read(result.with_extension("json")).map_err(not_started)?;
        read(&written).ok_or_else(no_words)
    }

    /// Like [`Self::words`] for several files. The model, which takes a while to open, is opened only once. The program
    /// leaves a file with the words next to each sound.
    pub fn words_in_each(&self, sounds: &[PathBuf], language: &str, stop: &Stop) -> Result<Vec<Vec<Phrase>>, Error> {
        let Some((first, others)) = sounds.split_first() else { return Ok(Vec::new()) };
        let mut listen = self.listening(first, language);
        listen.extend(arguments!["-ml", "1", "-sow", "-oj", "-nfa", "-dtw", "large.v3.turbo"]);
        for sound in others {
            listen.extend(arguments!["-f", sound]);
        }
        let patience = LISTENING.max(SENTENCE * u32::try_from(sounds.len()).unwrap_or(u32::MAX));
        Run::new("whisper-cli", listen).patience(patience).wait(stop)?;
        let words = sounds.iter().map(|sound| {
            let mut result = sound.clone().into_os_string();
            result.push(".json");
            let written = fs::read(result).map_err(not_started)?;
            read(&written).map(|heard| heard.words).ok_or_else(no_words)
        });
        words.collect()
    }

    /// The whole text of a sound file, heard on its own. Without the times (`-nt`) it would lose much of a long file.
    pub fn text(&self, sound: &Path, language: &str, stop: &Stop) -> Result<String, Error> {
        let folder = tempfile::tempdir().map_err(not_started)?;
        let result = folder.path().join("text");
        let mut listen = self.listening(sound, language);
        listen.extend(arguments!["-np", "-otxt", "-of", &result]);
        Run::new("whisper-cli", listen).patience(LISTENING).wait(stop)?;
        let text = fs::read(result.with_extension("txt")).map_err(not_started)?;
        Ok(String::from_utf8_lossy(&text).split_whitespace().collect::<Vec<_>>().join(" "))
    }

    fn listening(&self, sound: &Path, language: &str) -> Vec<std::ffi::OsString> {
        // by itself it uses four threads, which leaves half of a small processor idle when there is no graphics chip to
        // do the work
        let threads = std::thread::available_parallelism().map_or(4, |count| count.get().clamp(4, 16));
        arguments!["-m", &self.0, "-t", threads.to_string(), "-l", language, "-f", sound]
    }
}

fn no_words() -> Error {
    not_started(io::Error::other("it wrote no words"))
}

fn not_started(reason: io::Error) -> Error {
    Error::NotStarted { program: "whisper-cli".into(), reason }
}

/// Reads the file `whisper-cli` writes. It may cut a letter in half at the end of a phrase.
fn read(written: &[u8]) -> Option<Heard> {
    #[derive(Deserialize)]
    struct Content {
        result: Option<Found>,
        transcription: Vec<Part>,
    }
    #[derive(Deserialize)]
    struct Found {
        language: String,
    }
    #[derive(Deserialize)]
    struct Part {
        offsets: Offsets,
        text: String,
    }
    /// Milliseconds.
    #[derive(Deserialize)]
    struct Offsets {
        from: f64,
        to: f64,
    }
    let content: Content = serde_json::from_str(&String::from_utf8_lossy(written)).ok()?;
    let phrases = content.transcription.into_iter().map(|part| Phrase {
        start: part.offsets.from / 1000.0,
        end: part.offsets.to / 1000.0,
        text: part.text.trim().to_owned(),
    });
    // [music] and (laughter) are not words
    let phrases = phrases.filter(|phrase| !phrase.text.is_empty() && !phrase.text.starts_with(['[', '('])).collect();
    Some(Heard { language: content.result.map(|found| found.language), words: phrases })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_that_are_not_words_are_left_out() {
        let written = b"{\"result\": {\"language\": \"en\"}, \"transcription\": [
            {\"offsets\": {\"from\": 0, \"to\": 1500}, \"text\": \" Hi \xc3\"},
            {\"offsets\": {\"from\": 1500, \"to\": 2000}, \"text\": \" [Music]\"},
            {\"offsets\": {\"from\": 2000, \"to\": 2500}, \"text\": \"  \"}]}";
        let read_back = read(written).unwrap();
        assert_eq!(read_back.words, [Phrase { start: 0.0, end: 1.5, text: "Hi \u{fffd}".into() }]);
        assert_eq!(read_back.language.as_deref(), Some("en"));
        assert!(read(b"nothing").is_none());
    }
}
