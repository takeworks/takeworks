//! Finds what each word is in its sentence (a noun, a verb in the past), because "read", "wind" and "use" sound different with it.
//!
//! This is the small network of spaCy's `en_core_web_sm`: hashed tables for the shape of a word, then four layers that look at the
//! neighbours.

use std::{collections::HashMap, path::Path, sync::LazyLock};

use rmpv::Value;

use super::words::Word;
use crate::{
    Result,
    files::{Array, bytes, damaged, entry, json, message_pack, packed_array},
    numbers::{add, dot, largest},
};

const WIDTH: usize = 96;
const PIECES: usize = 3;
/// Empty words the network sees before and after each text.
const PADDING: usize = 4;
/// Tables for: plain spelling, first letter, last three letters, shape, a space follows, is space itself.
const TABLES: usize = 6;
const FIRST_SEED: u64 = 8;

/// Words that have a small fixed number in spaCy instead of a hash.
static SYMBOLS: LazyLock<HashMap<&str, u64>> = LazyLock::new(|| {
    include_str!("symbols.txt")
        .lines()
        .filter_map(|line| line.split_once(' '))
        .filter_map(|(id, name)| Some((name, id.parse().ok()?)))
        .collect()
});

/// One layer: a table of weights with three candidates for each number, of which the largest counts, then scaled.
#[derive(Debug)]
struct Layer {
    weights: Array,
    bias: Array,
    scale: Array,
    shift: Array,
}

/// The network.
#[derive(Debug)]
pub struct Tagger {
    tables: Vec<Array>,
    mix: Layer,
    layers: Vec<Layer>,
    weights: Array,
    bias: Array,
    labels: Vec<String>,
    norms: HashMap<u64, String>,
}

impl Tagger {
    /// Opens the network from the folder with `tok2vec`, `tagger` and `lookups.bin`.
    pub fn open(folder: &Path) -> Result<Self> {
        let words = folder.join("tok2vec");
        let mut parts = parameters(&words)?.into_iter();
        let mut next = || parts.next().ok_or_else(|| damaged(&words, "a part is missing"));
        let tables = (0..TABLES).map(|_| next()).collect::<Result<Vec<_>>>()?;
        let mut layer = |inputs: usize| {
            let layer = Layer { weights: next()?, bias: next()?, scale: next()?, shift: next()? };
            let sizes =
                [layer.weights.data.len(), layer.bias.data.len(), layer.scale.data.len(), layer.shift.data.len()];
            let right = sizes == [WIDTH * PIECES * inputs, WIDTH * PIECES, WIDTH, WIDTH];
            right.then_some(layer).ok_or_else(|| damaged(&words, "a layer has the wrong size"))
        };
        let mix = layer(WIDTH * TABLES)?;
        let layers = (0..PADDING).map(|_| layer(WIDTH * 3)).collect::<Result<Vec<_>>>()?;
        if tables.iter().any(|table| table.width() != WIDTH || table.data.is_empty()) {
            return Err(damaged(&words, "a table has the wrong size"));
        }
        let choice = folder.join("tagger");
        let [weights, bias] =
            <[Array; 2]>::try_from(parameters(&choice)?).map_err(|_| damaged(&choice, "a part is missing"))?;
        let names = folder.join("tagger.json");
        let labels: Vec<String> = json(&names)?["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| Some(l.as_str()?.to_owned()))
            .collect();
        if labels.is_empty() || weights.data.len() != labels.len() * WIDTH || bias.data.len() != labels.len() {
            return Err(damaged(&choice, "the kinds of words do not fit"));
        }
        Ok(Self { tables, mix, layers, weights, bias, labels, norms: norms(&folder.join("lookups.bin"))? })
    }

    /// The tag of each word.
    pub fn tags(&self, words: &[Word]) -> Vec<&str> {
        let mut rows = vec![[0f32; WIDTH]; words.len() + 2 * PADDING];
        for (row, word) in rows[PADDING..].iter_mut().zip(words) {
            *row = self.mix.run(&self.describe(word));
        }
        for layer in &self.layers {
            let empty = [0f32; WIDTH];
            let around = |at: usize| {
                [
                    at.checked_sub(1).map_or(&empty, |before| &rows[before]),
                    &rows[at],
                    rows.get(at + 1).unwrap_or(&empty),
                ]
            };
            let changes: Vec<_> =
                (0..rows.len()).map(|at| layer.run(&around(at).map(|row| row.as_slice()).concat())).collect();
            for (row, change) in rows.iter_mut().zip(changes) {
                add(row, &change);
            }
        }
        rows[PADDING..PADDING + words.len()].iter().map(|row| self.best(row)).collect()
    }

    fn best(&self, row: &[f32; WIDTH]) -> &str {
        let scores = (0..self.labels.len()).map(|at| dot(self.weights.row(at), row) + self.bias.data[at]);
        &self.labels[largest(scores)]
    }

    /// What the network sees of a word on its own.
    fn describe(&self, word: &Word) -> Vec<f32> {
        let text = &word.text;
        let last_three = text.char_indices().rev().nth(2).map_or(0, |(at, _)| at);
        let first = text.chars().next().map(String::from).unwrap_or_default();
        let is_space = !text.is_empty() && text.chars().all(char::is_whitespace);
        let norm = word.norm.clone().unwrap_or_else(|| self.norm(text));
        let ids =
            [id(&norm), id(&first), id(&text[last_three..]), id(&shape(text)), word.space.into(), is_space.into()];
        let mut numbers = vec![0f32; WIDTH * TABLES];
        for (((table, id), seed), numbers) in
            self.tables.iter().zip(ids).zip(FIRST_SEED..).zip(numbers.as_chunks_mut::<WIDTH>().0)
        {
            let rows = table.data.len() / WIDTH;
            for hash in four_hashes(id, seed) {
                add(numbers, table.row(hash as usize % rows));
            }
        }
        numbers
    }

    fn norm(&self, text: &str) -> String {
        self.norms
            .get(&id(text))
            .cloned()
            .unwrap_or_else(|| plain_mark(text).map_or_else(|| text.to_lowercase(), str::to_owned))
    }
}

impl Layer {
    fn run(&self, input: &[f32]) -> [f32; WIDTH] {
        let mut row: [f32; WIDTH] = std::array::from_fn(|at| {
            let candidates = (at * PIECES..(at + 1) * PIECES)
                .map(|piece| dot(self.weights.row(piece), input) + self.bias.data[piece]);
            candidates.fold(f32::NEG_INFINITY, f32::max)
        });
        let mean = row.iter().sum::<f32>() / WIDTH as f32;
        let spread = row.iter().map(|n| (n - mean).powi(2)).sum::<f32>() / WIDTH as f32 + 1e-8;
        for ((number, scale), shift) in row.iter_mut().zip(&self.scale.data).zip(&self.shift.data) {
            *number = (*number - mean) / spread.sqrt() * scale + shift;
        }
        row
    }
}

/// The tables of a saved network, in the order the network uses them.
fn parameters(path: &Path) -> Result<Vec<Array>> {
    let file = message_pack(path)?;
    let layers =
        entry(&file, "params").and_then(Value::as_array).ok_or_else(|| damaged(path, "it holds no numbers"))?;
    let mut tables = Vec::new();
    for layer in layers {
        for name in ["E", "W", "G", "b"] {
            if let Some(table) = entry(layer, name) {
                tables.push(packed_array(table).ok_or_else(|| damaged(path, "a table cannot be read"))?);
            }
        }
    }
    Ok(tables)
}

fn norms(path: &Path) -> Result<HashMap<u64, String>> {
    if bytes(path)?.is_empty() {
        return Ok(HashMap::new());
    }
    let file = message_pack(path)?;
    let table = entry(&file, "lexeme_norm")
        .and_then(Value::as_map)
        .ok_or_else(|| damaged(path, "the spellings are missing"))?;
    Ok(table.iter().filter_map(|(id, norm)| Some((id.as_u64()?, norm.as_str()?.to_owned()))).collect())
}

/// Marks that count as another, simpler mark.
fn plain_mark(text: &str) -> Option<&'static str> {
    Some(match text {
        "'s" | "'S" | "’s" | "’S" => "'s",
        "’" | "‘" | "´" | "`" => "'",
        "”" | "“" | "''" | "``" | "´´" | "„" | "»" | "«" | "‘‘" | "’’" => "\"",
        "？" => "?",
        "！" => "!",
        "，" => ",",
        "；" => ";",
        "：" => ":",
        "。" | "।" => ".",
        "…" => "...",
        "—" | "–" | "--" | "---" | "——" => "-",
        "€" | "£" | "¥" | "฿" | "US$" | "C$" | "A$" | "₺" | "₹" | "৳" | "₩" | "Mex$" | "₣" | "E£" => {
            "$"
        }
        _ => return None,
    })
}

/// The outline of a word: "Xxxxx" for "Kitchen", "d,ddd" for "3,000". The same sign counts four times at most.
fn shape(text: &str) -> String {
    if text.chars().count() >= 100 {
        return "LONG".to_owned();
    }
    let (mut shape, mut last, mut repeats) = (String::new(), None, 0);
    for letter in text.chars() {
        let sign = match letter {
            _ if letter.is_uppercase() => 'X',
            _ if letter.is_alphabetic() => 'x',
            _ if letter.is_numeric() => 'd',
            _ => letter,
        };
        repeats = if last == Some(sign) { repeats + 1 } else { 0 };
        last = Some(sign);
        if repeats < 4 {
            shape.push(sign);
        }
    }
    shape
}

/// The number that stands for a text.
fn id(text: &str) -> u64 {
    if text.is_empty() { 0 } else { SYMBOLS.get(text).copied().unwrap_or_else(|| murmur2(text.as_bytes())) }
}

/// MurmurHash64A with the seed 1.
fn murmur2(bytes: &[u8]) -> u64 {
    const M: u64 = 0xc6a4_a793_5bd1_e995;
    let mut hash = 1 ^ (bytes.len() as u64).wrapping_mul(M);
    let (blocks, rest) = bytes.as_chunks::<8>();
    for block in blocks {
        let mut k = u64::from_le_bytes(*block).wrapping_mul(M);
        k = (k ^ (k >> 47)).wrapping_mul(M);
        hash = (hash ^ k).wrapping_mul(M);
    }
    if !rest.is_empty() {
        let tail = rest.iter().rev().fold(0u64, |all, byte| (all << 8) | u64::from(*byte));
        hash = (hash ^ tail).wrapping_mul(M);
    }
    hash = (hash ^ (hash >> 47)).wrapping_mul(M);
    hash ^ (hash >> 47)
}

/// MurmurHash3 of one number, as four places in a table.
fn four_hashes(id: u64, seed: u64) -> [u32; 4] {
    let finish = |mut h: u64| {
        h = (h ^ (h >> 33)).wrapping_mul(0xff51_afd7_ed55_8ccd);
        h = (h ^ (h >> 33)).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    };
    let mut first =
        id.wrapping_mul(0x87c3_7b91_1142_53d5).rotate_left(31).wrapping_mul(0x4cf5_ad43_2745_937f) ^ seed ^ 8;
    let mut second = seed ^ 8;
    first = first.wrapping_add(second);
    second = second.wrapping_add(first);
    (first, second) = (finish(first), finish(second));
    first = first.wrapping_add(second);
    second = second.wrapping_add(first);
    [first as u32, (first >> 32) as u32, second as u32, (second >> 32) as u32]
}
