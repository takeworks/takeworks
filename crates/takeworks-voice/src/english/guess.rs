//! Guesses how a word sounds from its letters, for names and brands that no dictionary has.
//!
//! The network and its numbers come from g2p_en (Kyubyong Park, Apache-2.0).

use std::{collections::HashMap, path::Path};

use crate::{
    Result,
    files::{Array, damaged, npz},
    numbers::{dot, largest},
};

const HIDDEN: usize = 256;
const LONGEST: usize = 24;
/// The sounds the network knows. The first four are signs: nothing, unknown, start and end.
const SOUNDS: &str = "<pad> <unk> <s> </s> AA0 AA1 AA2 AE0 AE1 AE2 AH0 AH1 AH2 AO0 AO1 AO2 AW0 AW1 AW2 AY0 AY1 AY2 B CH D DH EH0 EH1 EH2 ER0 ER1 ER2 EY0 EY1 EY2 F G HH IH0 IH1 IH2 IY0 IY1 IY2 JH K L M N NG OW0 OW1 OW2 OY0 OY1 OY2 P R S SH T TH UH0 UH1 UH2 UW UW0 UW1 UW2 V W Y Z ZH";
const START: usize = 2;
const END: usize = 3;

/// One half of the network, with its tables.
#[derive(Debug)]
struct Gate {
    letters: Array,
    input: Array,
    input_bias: Array,
    memory: Array,
    memory_bias: Array,
}

/// The network.
#[derive(Debug)]
pub struct Guess {
    reader: Gate,
    speaker: Gate,
    weights: Array,
    bias: Array,
}

impl Guess {
    /// Opens the network from g2p_en's `checkpoint20.npz`.
    pub fn open(path: &Path) -> Result<Self> {
        let mut tables = npz(path)?;
        let sounds = SOUNDS.split(' ').count();
        let reader = gate(path, &mut tables, "enc", 29)?;
        let speaker = gate(path, &mut tables, "dec", sounds)?;
        Ok(Self {
            reader,
            speaker,
            weights: take(path, &mut tables, "fc_w", sounds * HIDDEN)?,
            bias: take(path, &mut tables, "fc_b", sounds)?,
        })
    }

    /// The sounds of a word.
    pub fn sounds(&self, word: &str) -> String {
        let mut memory = vec![0f32; HIDDEN];
        let letters = word
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_lowercase() { c as usize - 'a' as usize + 3 } else { 1 })
            .collect::<Vec<_>>();
        for letter in letters.into_iter().chain([2]) {
            memory = self.reader.step(letter, &memory);
        }
        let (mut last, mut said) = (START, String::new());
        for _ in 0..LONGEST {
            memory = self.speaker.step(last, &memory);
            last = largest((0..self.bias.data.len()).map(|at| dot(self.weights.row(at), &memory) + self.bias.data[at]));
            if last == END {
                break;
            }
            if last > END {
                said.push_str(&spelled(SOUNDS.split(' ').nth(last).unwrap_or_default()));
            }
        }
        said
    }
}

impl Gate {
    fn step(&self, letter: usize, memory: &[f32]) -> Vec<f32> {
        let seen = self.letters.row(letter);
        let input = |at: usize| dot(self.input.row(at), seen) + self.input_bias.data[at];
        let kept = |at: usize| dot(self.memory.row(at), memory) + self.memory_bias.data[at];
        let gate = |at: usize| 1.0 / (1.0 + (-(input(at) + kept(at))).exp());
        let next = |at: usize| {
            let (reset, update) = (gate(at), gate(HIDDEN + at));
            (1.0 - update) * (input(2 * HIDDEN + at) + reset * kept(2 * HIDDEN + at)).tanh() + update * memory[at]
        };
        (0..HIDDEN).map(next).collect()
    }
}

fn gate(path: &Path, tables: &mut HashMap<String, Array>, name: &str, signs: usize) -> Result<Gate> {
    let mut part = |end: &str, count: usize| take(path, tables, &format!("{name}_{end}"), count);
    Ok(Gate {
        letters: part("emb", signs * HIDDEN)?,
        input: part("w_ih", 3 * HIDDEN * HIDDEN)?,
        input_bias: part("b_ih", 3 * HIDDEN)?,
        memory: part("w_hh", 3 * HIDDEN * HIDDEN)?,
        memory_bias: part("b_hh", 3 * HIDDEN)?,
    })
}

fn take(path: &Path, tables: &mut HashMap<String, Array>, name: &str, count: usize) -> Result<Array> {
    tables
        .remove(name)
        .filter(|table| table.data.len() == count)
        .ok_or_else(|| damaged(path, format!("{name} is missing or has the wrong size")))
}

/// A sound of the network in the signs the voice reads.
fn spelled(sound: &str) -> String {
    let stress = sound.chars().last().filter(char::is_ascii_digit);
    let name = sound.trim_end_matches(|c: char| c.is_ascii_digit());
    let unstressed = matches!(stress, None | Some('0'));
    let sign = match name {
        "AH" if unstressed => "ə",
        "ER" if unstressed => "əɹ",
        "AA" => "ɑ",
        "AE" => "æ",
        "AH" => "ʌ",
        "AO" => "ɔ",
        "AW" => "W",
        "AY" => "I",
        "EH" => "ɛ",
        "ER" => "ɜɹ",
        "EY" => "A",
        "IH" => "ɪ",
        "IY" => "i",
        "OW" => "O",
        "OY" => "Y",
        "UH" => "ʊ",
        "UW" => "u",
        "CH" => "ʧ",
        "JH" => "ʤ",
        "DH" => "ð",
        "TH" => "θ",
        "SH" => "ʃ",
        "ZH" => "ʒ",
        "NG" => "ŋ",
        "HH" => "h",
        "R" => "ɹ",
        "G" => "ɡ",
        "Y" => "j",
        other => return other.to_lowercase(),
    };
    let mark = match stress {
        Some('1') => "ˈ",
        Some('2') => "ˌ",
        _ => "",
    };
    format!("{mark}{sign}")
}
