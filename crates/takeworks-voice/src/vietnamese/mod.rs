//! The Vietnamese voices: VieNeu-TTS v3 Turbo (Apache-2.0) with the sound codec MOSS-Audio-Tokenizer-Nano (Apache-2.0).

mod joining;
mod language;
mod sentences;
mod speaker;
mod tokens;

use std::{collections::HashMap, path::Path};

pub use speaker::Choice;

use crate::{
    Error, Result, Sound,
    files::{damaged, json},
};
use joining::{Doubt, join};
use language::{Language, most_frames};
use speaker::{Person, Speaker};
use tokens::Tokens;

/// Folder of the model that speaks. The names are those of the first installs.
const VOICE: &str = "pnnbao-ump--VieNeu-TTS-v3-Turbo/onnx_update";
/// Folder of the model that turns codes into sound.
const CODEC: &str = "OpenMOSS-Team--MOSS-Audio-Tokenizer-Nano-ONNX";
/// How often a doubtful short text is read again.
const MORE_TRIES: usize = 2;
/// The first code of a frame that only says the sample had ended. It is a click, not a part of the voice.
const END_OF_SAMPLE: i64 = 455;

/// A part of a text as the model reads it.
#[derive(Clone, Debug)]
pub struct Read {
    /// The text with numbers and signs written out.
    pub text: String,
    /// Its signs.
    pub signs: String,
    /// The signs as the numbers the model knows.
    pub ids: Vec<i64>,
}

/// The voices, ready to read.
#[derive(Debug)]
pub struct Vietnamese {
    language: Language,
    tokens: Tokens,
    speaker: Speaker,
    people: HashMap<String, Person>,
    /// How freely the voice reads.
    pub choice: Choice,
}

impl Vietnamese {
    /// Opens the models in `models`, and the dictionary and the voices in `language`.
    pub fn open(models: &Path, language: &Path) -> Result<Self> {
        let voice = models.join(VOICE);
        Ok(Self {
            language: Language::open(&language.join("sea_g2p.bin"))?,
            tokens: Tokens::open(&voice.join("tokenizer.json"))?,
            speaker: Speaker::open(&voice, &models.join(CODEC))?,
            people: people(&language.join("voices.json"))?,
            choice: Choice::default(),
        })
    }

    /// How a text is read, without reading it.
    pub fn parts(&self, text: &str) -> Vec<Read> {
        let (parts, _) = self.language.parts(text);
        parts
            .into_iter()
            .map(|part| Read { ids: self.tokens.ids(&part.signs), text: part.text, signs: part.signs })
            .collect()
    }

    /// Reads a text aloud. Each reading sounds a little different.
    pub fn read(&mut self, text: &str, voice: &str) -> Result<Sound> {
        let person = self.people.get(voice).ok_or_else(|| Error::NoSuchVoice(voice.to_owned()))?;
        let (parts, gaps) = self.language.parts(text);
        let mut read = Vec::with_capacity(parts.len());
        for part in &parts {
            let (ids, most) = (self.tokens.ids(&part.signs), most_frames(&part.signs));
            let mut best: Option<(Doubt, Vec<f32>)> = None;
            for _ in 0..=MORE_TRIES {
                let frames = self.speaker.say(&ids, person, most, self.choice)?;
                let samples = self.speaker.sound(&frames)?;
                let doubt = Doubt::about(&samples, &part.signs, frames.len(), most);
                if best.as_ref().is_none_or(|(least, _)| doubt < *least) {
                    best = Some((doubt, samples));
                }
                if best.as_ref().is_some_and(|(doubt, _)| !doubt.suspicious) {
                    break;
                }
            }
            read.extend(best.map(|(_, samples)| samples));
        }
        Ok(join(&read, &gaps))
    }
}

/// The people whose voices can be used, also under their older names.
fn people(path: &Path) -> Result<HashMap<String, Person>> {
    let file = json(path)?;
    let mut people = HashMap::new();
    for (name, voice) in file["presets"].as_object().ok_or_else(|| damaged(path, "the voices are missing"))? {
        let person = person(voice).ok_or_else(|| damaged(path, format!("the voice {name} cannot be read")))?;
        for other in voice["aliases"].as_array().into_iter().flatten().filter_map(|name| name.as_str()) {
            people.entry(other.to_owned()).or_insert_with(|| person.clone());
        }
        people.insert(name.clone(), person);
    }
    Ok(people)
}

fn person(voice: &serde_json::Value) -> Option<Person> {
    let character =
        voice["speaker_emb"].as_array()?.iter().map(|n| n.as_f64().map(|n| n as f32)).collect::<Option<_>>()?;
    let frame =
        |frame: &serde_json::Value| frame.as_array()?.iter().map(serde_json::Value::as_i64).collect::<Option<Vec<_>>>();
    let mut sample = voice["codes"].as_array()?.iter().map(frame).collect::<Option<Vec<_>>>()?;
    if sample.len() > 1 && sample.last().and_then(|frame| frame.first()) == Some(&END_OF_SAMPLE) {
        sample.pop();
    }
    Some(Person { character, sample })
}
