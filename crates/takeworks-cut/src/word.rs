//! Words that were heard.

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{Loudness, Part, round};

/// One word and when it is said. Saved as `[text, start, end, part]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word(pub String, pub f64, pub f64, #[serde(default)] pub usize);

impl Word {
    /// The word without signs, in small letters.
    pub fn plain(&self) -> String {
        plain(&self.0)
    }
}

/// A word without signs, in small letters. Empty when it is only signs.
pub fn plain(word: &str) -> String {
    word.nfc().collect::<String>().to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()
}

/// The words of a text that are more than signs.
pub(crate) fn spoken(text: &str) -> Vec<String> {
    text.split_whitespace().map(plain).filter(|word| !word.is_empty()).collect()
}

/// Listening sometimes pins the first word of a sentence to the breath before it. A word stretched over a long silence
/// moves to where the sound starts.
pub fn settle(words: &mut [Word], parts: &[Part], sounds: &[Loudness]) {
    for k in 0..words.len().saturating_sub(1) {
        let (Word(text, start, end, part), next) = (words[k].clone(), words[k + 1].clone());
        let is_last = text.ends_with(['.', '?', '!', ',', ';', ':', '…']);
        if next.3 != part || next.1 - start < 1.2 || end - start < 1.0 || is_last {
            continue;
        }
        let (Some(sound), Some(offset)) = (sounds.get(part), parts.get(part).map(|part| part.start)) else { continue };
        let step = |second: f64| ((second - offset) * 100.0).max(0.0) as usize;
        let (from, to, loud) = (step(start), step(next.1), sound.percentile(80.0));
        if sound.mean(from + 30, to.saturating_sub(10)) > loud * 0.1 || sound.mean(from, from + 45) > loud * 0.3 {
            continue;
        }
        let starts = (from + 30..sound.0.len().min(to + 60)).find(|&step| sound.0[step] > loud * 0.25);
        let Some(starts) = starts else { continue };
        let starts = round(offset + starts as f64 / 100.0, 2);
        let after = words.get(k + 2).filter(|word| word.3 == part).map_or(starts + 9.0, |word| word.1);
        if starts + 0.26 > after {
            continue; // no room left before the word after next: the timing is unclear, leave it
        }
        (words[k].1, words[k].2) = (starts, round(starts + 0.2, 2));
        let next = &mut words[k + 1];
        next.1 = next.1.max(round(starts + 0.2, 2));
        next.2 = next.2.max(round(next.1 + 0.06, 2));
    }
}
