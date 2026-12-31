//! Turns the signs into the numbers the model knows, by joining the pairs of letters it was taught with (byte pair encoding).

use std::{collections::HashMap, path::Path, sync::LazyLock};

use fancy_regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::{
    Result,
    files::{damaged, json},
};

static WORDS: LazyLock<Regex> = LazyLock::new(|| {
    let ends = r"(?i:'s|'t|'re|'ve|'m|'ll|'d)";
    Regex::new(&format!(
        r"{ends}|[^\r\n\p{{L}}\p{{N}}]?\p{{L}}+|\p{{N}}| ?[^\s\p{{L}}\p{{N}}]+[\r\n]*|\s*[\r\n]+|\s+(?!\S)|\s+"
    ))
    .expect("a fixed pattern")
});
static SIGN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<\|\w+\|>").expect("a fixed pattern"));

/// The letters and pairs the model knows.
#[derive(Debug)]
pub struct Tokens {
    ids: HashMap<String, i64>,
    ranks: HashMap<(String, String), usize>,
}

impl Tokens {
    /// Reads them from the model's `tokenizer.json`.
    pub fn open(path: &Path) -> Result<Self> {
        let file = json(path)?;
        let model = &file["model"];
        let ids = model["vocab"].as_object().ok_or_else(|| damaged(path, "the letters are missing"))?;
        let pairs = model["merges"].as_array().ok_or_else(|| damaged(path, "the pairs are missing"))?;
        let pair = |(rank, pair): (usize, &serde_json::Value)| {
            Some(((pair[0].as_str()?.to_owned(), pair[1].as_str()?.to_owned()), rank))
        };
        Ok(Self {
            ids: ids.iter().filter_map(|(text, id)| Some((text.clone(), id.as_i64()?))).collect(),
            ranks: pairs
                .iter()
                .enumerate()
                .map(pair)
                .collect::<Option<_>>()
                .ok_or_else(|| damaged(path, "a pair cannot be read"))?,
        })
    }

    /// The numbers of a text.
    pub fn ids(&self, text: &str) -> Vec<i64> {
        let (mut ids, mut start) = (Vec::new(), 0);
        for sign in SIGN.find_iter(text).flatten() {
            if let Some(id) = self.ids.get(sign.as_str()) {
                self.add(&text[start..sign.start()], &mut ids);
                ids.push(*id);
                start = sign.end();
            }
        }
        self.add(&text[start..], &mut ids);
        ids
    }

    fn add(&self, text: &str, ids: &mut Vec<i64>) {
        let text: String = text.nfc().collect();
        for word in WORDS.find_iter(&text).flatten() {
            let mut pieces: Vec<String> = word.as_str().bytes().map(|byte| letter(byte).to_string()).collect();
            while let Some((_, at)) = self.best_pair(&pieces) {
                let second = pieces.remove(at + 1);
                pieces[at].push_str(&second);
            }
            ids.extend(pieces.iter().filter_map(|piece| self.ids.get(piece)));
        }
    }

    /// The pair that was learned first.
    fn best_pair(&self, pieces: &[String]) -> Option<(usize, usize)> {
        let pairs = pieces.windows(2).enumerate();
        pairs.filter_map(|(at, pair)| Some((*self.ranks.get(&(pair[0].clone(), pair[1].clone()))?, at))).min()
    }
}

/// The printable letter that stands for a byte.
fn letter(byte: u8) -> char {
    match byte {
        b'!'..=b'~' | 0xa1..=0xac | 0xae..=0xff => char::from(byte),
        // the others follow each other from 256 on
        0..=b' ' => char::from_u32(256 + u32::from(byte)).unwrap_or_default(),
        0x7f..=0xa0 => char::from_u32(256 + 33 + u32::from(byte) - 0x7f).unwrap_or_default(),
        0xad => char::from_u32(256 + 67).unwrap_or_default(),
    }
}
