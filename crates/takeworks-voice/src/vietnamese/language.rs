//! Turns Vietnamese text, with English words in it, into the signs the model reads. The hard part is done by sea-g2p (Apache-2.0).

use std::{path::Path, sync::LazyLock};

use fancy_regex::Regex;
use sea_g2p_rs::{g2p::G2PEngine, lang::vi::Normalizer, punc::apply_punc_norm};

use super::sentences::{Gap, LONGEST, join_short, parts, sentences};
use crate::{Error, Result, files::damaged};

/// The most frames of sound for one sign, and what is always allowed on top.
const FRAMES_PER_SIGN: usize = 2;
const EXTRA_FRAMES: usize = 24;
/// A text of one syllable gets this many frames, each further one a few more.
const FRAMES_OF_ONE: usize = 13;
const FRAMES_OF_MORE: usize = 5;

static CUE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[[^\]]+\]|<\|emotion_\d+\|>").expect("a fixed pattern"));
static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<\|emotion_\d+\|>|</?en>").expect("a fixed pattern"));

/// The dictionaries and rules of the language.
pub struct Language {
    normalizer: Normalizer,
    engine: G2PEngine,
}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.debug_struct("Language").finish_non_exhaustive()
    }
}

/// A part of a text, ready for the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The text with numbers and signs written out.
    pub text: String,
    /// The signs the model reads.
    pub signs: String,
}

impl Language {
    /// Opens the dictionary.
    pub fn open(path: &Path) -> Result<Self> {
        let name = path.to_str().ok_or_else(|| damaged(path, "its name cannot be read"))?;
        let engine = G2PEngine::new(name).map_err(|source| Error::File { path: path.to_owned(), source })?;
        Ok(Self { normalizer: Normalizer::new("vi", Some(name)), engine })
    }

    /// The parts of a text and what lies between them.
    pub fn parts(&self, text: &str) -> (Vec<Part>, Vec<Gap>) {
        let (mut texts, mut gaps) = (Vec::<String>::new(), Vec::new());
        for paragraph in text.split(['\r', '\n']).filter(|paragraph| !paragraph.trim().is_empty()) {
            // sentences are found first, because writing the text out removes quotes and brackets
            let written: Vec<String> = sentences(paragraph).iter().map(|sentence| self.write_out(sentence)).collect();
            for (at, part) in parts(&written, LONGEST).iter().map(|part| apply_punc_norm(part)).enumerate() {
                if let Some(before) = texts.last() {
                    gaps.push(if at == 0 { Gap::Paragraph } else { Gap::after(before) });
                }
                texts.push(part);
            }
        }
        join_short(&mut texts, &mut gaps);
        (texts.into_iter().map(|text| Part { signs: self.signs(&text), text }).collect(), gaps)
    }

    /// Numbers, dates and signs as words. A cue like "[cười]" stays as the sign the model laughs at.
    fn write_out(&self, sentence: &str) -> String {
        let pieces = pieces(sentence).into_iter().map(|piece| match piece {
            Piece::Cue(sign) => sign,
            Piece::Text(text) => self.normalizer.normalize(text, false),
        });
        pieces.filter(|piece| !piece.is_empty()).collect::<Vec<_>>().join(" ")
    }

    fn signs(&self, text: &str) -> String {
        let say = |text: &str, ends: bool| self.engine.phonemize(&self.normalizer.normalize(text, ends));
        let pieces = pieces(text);
        if !pieces.iter().any(|piece| matches!(piece, Piece::Cue(_))) {
            return if text.is_empty() { String::new() } else { say(text, true) };
        }
        let mut signs = String::new();
        for piece in pieces {
            let (more, attached) = match piece {
                Piece::Cue(sign) => (sign, false),
                Piece::Text(text) => {
                    let said = say(text, false);
                    let attached = said.starts_with(|c| ".,!?;:…)]}\"'’”".contains(c));
                    (said, attached)
                }
            };
            if !signs.is_empty() && !more.is_empty() && !attached {
                signs.push(' ');
            }
            signs.push_str(&more);
        }
        apply_punc_norm(&signs)
    }
}

enum Piece<'a> {
    Text(&'a str),
    Cue(String),
}

/// The text between cues, and the cues. A bracket that is no cue is text.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let (mut pieces, mut start) = (Vec::new(), 0);
    for found in CUE.find_iter(text).flatten() {
        let Some(sign) = cue(found.as_str()) else { continue };
        pieces.push(Piece::Text(&text[start..found.start()]));
        pieces.push(Piece::Cue(sign));
        start = found.end();
    }
    pieces.push(Piece::Text(&text[start..]));
    pieces.retain(|piece| !matches!(piece, Piece::Text(text) if text.trim().is_empty()));
    pieces
}

/// The sign for a laugh, a sigh or a cleared throat.
fn cue(text: &str) -> Option<String> {
    let Some(name) = text.strip_prefix('[') else { return Some(text.to_owned()) };
    let number = match name.trim_end_matches(']').trim().to_lowercase().as_str() {
        "chuckle" | "cười" | "cuoi" => 1,
        "sigh" | "thở dài" | "tho dai" => 2,
        "clear throat" | "hắng giọng" | "hang giong" => 3,
        _ => return None,
    };
    Some(format!("<|emotion_{number}|>"))
}

/// Whether the text is only a laugh or a sigh, without a word.
pub fn is_only_cue(signs: &str) -> bool {
    signs.contains("<|emotion_") && !MARKUP.replace_all(signs, "").contains(char::is_alphabetic)
}

/// The most frames a reading of these signs can take. More means the model says words that are not there.
pub fn most_frames(signs: &str) -> usize {
    let length = MARKUP.replace_all(signs, "").chars().count();
    let most = EXTRA_FRAMES + FRAMES_PER_SIGN * length;
    if is_only_cue(signs) {
        return most.min(FRAMES_OF_ONE);
    }
    let syllables = syllables(signs).max(1);
    if signs.contains("<|emotion_") || syllables > 4 || length > 24 * syllables {
        return most;
    }
    most.min(FRAMES_OF_ONE + FRAMES_OF_MORE * (syllables - 1))
}

/// How many syllables the signs have: one for a Vietnamese word, one for each group of vowels in an English one.
pub fn syllables(signs: &str) -> usize {
    let signs = MARKUP.replace_all(signs, "");
    signs
        .split_whitespace()
        .filter(|word| word.contains(char::is_alphabetic))
        .map(|word| vowel_groups(word).max(1))
        .sum()
}

fn vowel_groups(word: &str) -> usize {
    let (mut groups, mut in_vowel, mut consonant) = (0, false, true);
    for sign in word.chars() {
        match sign {
            _ if "aeiouyæɐɑɒɔəɘɛɜɤɯɵøœʉʊʌɪɨɚɝᵻᵿ".contains(sign) => {
                groups += usize::from(!in_vowel && consonant);
                (in_vowel, consonant) = (true, false);
            }
            // a stress mark after a vowel starts the next syllable
            'ˈ' | 'ˌ' if groups > 0 => (in_vowel, consonant) = (false, true),
            'ː' | 'ˈ' | 'ˌ' => in_vowel = false,
            _ if sign.is_numeric() => in_vowel = false,
            _ => (in_vowel, consonant) = (false, true),
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_syllables_are_counted_as_in_python() {
        let texts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/vietnamese.json")).unwrap();
        for text in texts["texts"].as_array().unwrap() {
            for (at, signs) in text["phonemes"].as_array().unwrap().iter().enumerate() {
                let signs = signs.as_str().unwrap();
                assert_eq!(syllables(signs), text["syllables"][at], "{signs}");
                assert_eq!(most_frames(signs), text["most_frames"][at], "{signs}");
            }
        }
    }

    #[test]
    fn cues_are_found_between_words() {
        let found = |text| {
            let show = |piece| match piece {
                Piece::Text(text) => text.to_owned(),
                Piece::Cue(sign) => sign,
            };
            pieces(text).into_iter().map(show).collect::<Vec<_>>()
        };
        assert_eq!(found("Thật? [cười] Ừ [sic]."), ["Thật? ", "<|emotion_1|>", " Ừ [sic]."]);
        assert_eq!(found("[Thở dài]"), ["<|emotion_2|>"]);
        assert!(found("  ").is_empty());
    }
}
