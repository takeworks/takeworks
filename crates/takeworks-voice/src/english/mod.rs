//! The English voice: Kokoro-82M (hexgrad, Apache-2.0).

mod guess;
mod lexicon;
mod numbers;
mod pronounce;
mod stress;
mod tagger;
mod words;

use std::{collections::HashMap, path::Path};

use ort::{session::Session, value::Tensor};

pub use lexicon::{Accent, Lexicon};
pub use pronounce::{Reader, Tagged, sounds};

use crate::{
    Error, Result, Sound,
    files::{bytes, damaged, floats, json},
    model,
};

/// Samples in a second of this voice.
const RATE: u32 = 24_000;
/// Numbers that describe a voice for a text of one length.
const STYLE: usize = 256;
/// The model reads at most 510 signs at once.
const MOST_SIGNS: usize = 500;
/// A long text is cut at a space after this many signs.
const FEWEST_SIGNS: usize = 200;

/// The voice, ready to read.
#[derive(Debug)]
pub struct English {
    model: Session,
    signs: HashMap<char, i64>,
    reader: Reader,
    american: Lexicon,
    british: Lexicon,
    voices: std::path::PathBuf,
}

impl English {
    /// Opens the model and its voices in `models`, and the dictionaries in `language`.
    pub fn open(models: &Path, language: &Path) -> Result<Self> {
        let path = models.join("tokenizer.json");
        let file = json(&path)?;
        let signs = file["model"]["vocab"].as_object().ok_or_else(|| damaged(&path, "the signs are missing"))?;
        let signs = signs.iter().filter_map(|(sign, id)| Some((sign.chars().next()?, id.as_i64()?))).collect();
        Ok(Self {
            model: model::open(&models.join("model.onnx"), 4)?,
            signs,
            reader: Reader::open(language)?,
            american: Lexicon::open(language, Accent::American)?,
            british: Lexicon::open(language, Accent::British)?,
            voices: models.join("voices"),
        })
    }

    /// The signs the model reads for a text.
    pub fn sounds(&self, text: &str, voice: &str) -> String {
        let lexicon = if voice.starts_with('b') { &self.british } else { &self.american };
        self.reader.sounds(text, lexicon)
    }

    /// Reads a text aloud.
    pub fn read(&mut self, text: &str, voice: &str) -> Result<Sound> {
        let styles = self.styles(voice)?;
        let ids: Vec<i64> =
            self.sounds(text, voice).chars().filter_map(|sign| self.signs.get(&sign).copied()).collect();
        let space = self.signs.get(&' ').copied();
        let (mut rest, mut samples) = (ids.as_slice(), Vec::new());
        while !rest.is_empty() {
            let pause =
                || (FEWEST_SIGNS..MOST_SIGNS).rev().find(|at| Some(rest[*at]) == space).unwrap_or(MOST_SIGNS - 1);
            let (part, later) = rest.split_at(if rest.len() <= MOST_SIGNS { rest.len() } else { pause() });
            rest = later;
            let style = styles[part.len().min(styles.len() - 1)].to_vec();
            let signs: Vec<i64> = [&[0], part, &[0]].concat();
            let spoken = self.model.run(ort::inputs![
                "input_ids" => Tensor::from_array(([1, signs.len()], signs))?,
                "style" => Tensor::from_array(([1, STYLE], style))?,
                "speed" => Tensor::from_array(([1], vec![1f32]))?,
            ])?;
            samples.extend_from_slice(spoken[0].try_extract_tensor::<f32>()?.1);
        }
        if samples.is_empty() {
            samples = vec![0.0; RATE as usize / 10];
        }
        Ok(Sound { rate: RATE, samples })
    }

    /// The voice's character for each length of text.
    fn styles(&self, voice: &str) -> Result<Vec<[f32; STYLE]>> {
        let is_name = !voice.is_empty() && voice.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
        let path = self.voices.join(format!("{voice}.bin"));
        if !is_name || !path.exists() {
            return Err(Error::NoSuchVoice(voice.to_owned()));
        }
        let styles = floats(&bytes(&path)?).as_chunks::<STYLE>().0.to_vec();
        if styles.is_empty() { Err(damaged(&path, "it is empty")) } else { Ok(styles) }
    }
}
