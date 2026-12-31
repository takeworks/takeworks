//! Runs the model: signs in, sound out, one frame of 80 ms at a time. Follows VieNeu-TTS v3 Turbo (Apache-2.0).

use std::{
    borrow::Cow,
    collections::{HashMap, VecDeque},
    path::Path,
};

use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Tensor},
};

use crate::{
    Result,
    files::{Array, damaged, json, npz},
    model,
    numbers::{add, dot, largest},
};

/// Sounds chosen in the last frames are less likely to come again, so the voice does not get stuck.
const REMEMBERED: usize = 64;
/// The most frames of one reading, 24 seconds.
const MOST_FRAMES: usize = 300;

/// A person's voice: what it is like, and a short sample of it.
#[derive(Clone, Debug)]
pub struct Person {
    /// Numbers that describe the voice.
    pub character: Vec<f32>,
    /// The sample, as the codes of each frame.
    pub sample: Vec<Vec<i64>>,
}

/// How freely the next sound is chosen.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    /// Above 0, less likely sounds are chosen too. At 0 the voice reads the same every time.
    pub freedom: f32,
    /// Only this many of the likeliest sounds are looked at.
    pub most: usize,
    /// Of those, only as many as together have this chance.
    pub chance: f32,
    /// How much a sound that was just used is held back.
    pub repeat: f32,
}

impl Default for Choice {
    fn default() -> Self {
        Self { freedom: 0.8, most: 25, chance: 0.95, repeat: 1.2 }
    }
}

/// Numbers with a meaning, from the model's `config.json`.
#[derive(Debug)]
struct Signs {
    nothing: i64,
    text_start: i64,
    text_end: i64,
    speech: i64,
    speech_end: usize,
    sample: i64,
    style: i64,
}

/// The model.
#[derive(Debug)]
pub struct Speaker {
    start: Session,
    step: Session,
    frame: Session,
    sound: Session,
    signs: Signs,
    /// How many numbers describe one frame.
    width: usize,
    /// How many codes make one frame of sound.
    channels: usize,
    /// How many codes there are in each channel.
    codes: usize,
    heads: usize,
    text: Array,
    audio: Array,
    character: [Array; 4],
    epsilon: f32,
}

type Memory = Vec<(String, DynValue)>;

impl Speaker {
    /// Opens the model that speaks and the one that turns its codes into sound.
    pub fn open(folder: &Path, codec: &Path) -> Result<Self> {
        let path = folder.join("config.json");
        let config = json(&path)?;
        let number = |name: &str| {
            config[name].as_i64().filter(|n| *n >= 0).ok_or_else(|| damaged(&path, format!("{name} is missing")))
        };
        let signs = Signs {
            nothing: number("audio_pad_token_id")?,
            text_start: number("text_prompt_start_token_id")?,
            text_end: number("text_prompt_end_token_id")?,
            speech: number("speech_generation_start_token_id")?,
            speech_end: number("speech_generation_end_token_id")? as usize,
            sample: number("audio_ref_slot_token_id")?,
            style: number("default_style_token_id")?,
        };
        let (width, channels, heads) = (
            number("hidden_size")? as usize,
            number("n_vq")? as usize,
            number("local_num_attention_heads")?.max(1) as usize,
        );
        let path = folder.join("vieneu_v3_heads.npz");
        let mut tables = npz(&path)?;
        let mut take = |name: &str| {
            tables
                .remove(name)
                .filter(|t| !t.data.is_empty())
                .ok_or_else(|| damaged(&path, format!("{name} is missing")))
        };
        let (text, audio) = (take("text_emb")?, take("audio_emb")?);
        let character = [take("xvec_w")?, take("xvec_b")?, take("xvec_ln_w")?, take("xvec_ln_b")?];
        let epsilon = take("xvec_ln_eps")?.data[0];
        let codes = audio.shape.get(1).copied().unwrap_or_default();
        let fits = audio.shape == [channels, codes, width] && text.width() == width && signs.speech_end < text.shape[0];
        if !fits
            || character[0].shape.first() != Some(&width)
            || character[1..].iter().any(|table| table.data.len() != width)
        {
            return Err(damaged(&path, "the tables do not fit the model"));
        }
        let threads = std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(1, 8));
        let open = |folder: &Path, name: &str| model::open(&folder.join(name), threads);
        Ok(Self {
            start: open(folder, "vieneu_prefill.onnx")?,
            step: open(folder, "vieneu_decode_step.onnx")?,
            frame: open(folder, "vieneu_acoustic_cached.onnx")?,
            sound: open(codec, "moss_audio_tokenizer_decode_full.onnx")?,
            signs,
            width,
            channels,
            codes,
            heads,
            text,
            audio,
            character,
            epsilon,
        })
    }

    /// Says the signs with a person's voice. The result is the codes of each frame.
    pub fn say(&mut self, ids: &[i64], person: &Person, most: usize, choice: Choice) -> Result<Vec<Vec<i64>>> {
        let anchor = self.anchor(&person.character);
        let silence = vec![self.signs.nothing; self.channels];
        let text = [&[self.signs.style, self.signs.text_start], ids, &[self.signs.text_end]].concat();
        let mut rows: Vec<f32> = text.iter().flat_map(|id| self.row(*id, &silence, &anchor)).collect();
        rows.extend(person.sample.iter().flat_map(|codes| self.row(self.signs.sample, codes, &anchor)));
        let length = rows.len() / self.width;
        let input = Tensor::from_array(([1, length, self.width], rows))?;
        let (states, mut memory) = remember(self.start.run(ort::inputs!["inputs_embeds" => input])?)?;
        let mut state = states[states.len() - self.width..].to_vec();
        let mut used = vec![Used::default(); self.channels];
        let mut frames = Vec::new();
        for at in 0..most.min(MOST_FRAMES) {
            let (codes, is_last) = self.next_frame(&state, &mut used, choice)?;
            let row = self.row(self.signs.speech, &codes, &anchor);
            frames.push(codes);
            if is_last {
                break;
            }
            let place = (length + at) as i64;
            let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
                ("inputs_embeds".into(), Tensor::from_array(([1, 1, self.width], row))?.into()),
                ("position_ids".into(), Tensor::from_array(([1, 1], vec![place]))?.into()),
            ];
            inputs.extend(memory.into_iter().map(|(name, value)| (name.into(), value.into())));
            (state, memory) = remember(self.step.run(inputs)?)?;
        }
        Ok(frames)
    }

    /// The sound of the frames.
    pub fn sound(&mut self, frames: &[Vec<i64>]) -> Result<Vec<f32>> {
        let codes: Vec<i32> = frames.iter().flatten().map(|code| *code as i32).collect();
        let outputs = self.sound.run(ort::inputs![
            "audio_codes" => Tensor::from_array(([1, frames.len(), self.channels], codes))?,
            "audio_code_lengths" => Tensor::from_array(([1], vec![frames.len() as i32]))?,
        ])?;
        let (shape, samples) = outputs[0].try_extract_tensor::<f32>()?;
        // both sides of the stereo sound become one
        let length = shape.last().map_or(0, |n| *n as usize).max(1);
        let sides = samples.len() / length;
        Ok((0..length)
            .map(|at| (0..sides).map(|side| samples[side * length + at]).sum::<f32>() / sides as f32)
            .collect())
    }

    /// What makes every frame sound like this person.
    fn anchor(&self, character: &[f32]) -> Vec<f32> {
        let [weights, bias, scale, shift] = &self.character;
        let mut row: Vec<f32> = (0..self.width).map(|at| dot(weights.row(at), character) + bias.data[at]).collect();
        let mean = row.iter().sum::<f32>() / self.width as f32;
        let spread = (row.iter().map(|n| (n - mean).powi(2)).sum::<f32>() / self.width as f32 + self.epsilon).sqrt();
        for ((number, scale), shift) in row.iter_mut().zip(&scale.data).zip(&shift.data) {
            *number = (*number - mean) / spread * scale + shift;
        }
        row
    }

    /// The numbers the model sees for one sign and the codes said with it.
    fn row(&self, sign: i64, codes: &[i64], anchor: &[f32]) -> Vec<f32> {
        let mut row = self.text.row(sign as usize).to_vec();
        for (channel, code) in codes.iter().enumerate().filter(|(_, code)| **code != self.signs.nothing) {
            add(&mut row, self.audio.row(channel * self.codes + *code as usize));
        }
        add(&mut row, anchor);
        row
    }

    /// Chooses the codes of the next frame one after the other. True when the voice has finished.
    fn next_frame(&mut self, state: &[f32], used: &mut [Used], choice: Choice) -> Result<(Vec<i64>, bool)> {
        let empty = || Tensor::<f32>::new(self.frame.allocator(), [1, self.heads, 0, self.width / self.heads]);
        let mut memory: Memory =
            vec![("past_k_0".to_owned(), empty()?.into_dyn()), ("past_v_0".to_owned(), empty()?.into_dyn())];
        let mut rows = [state, self.text.row(self.signs.speech as usize)].concat();
        let (mut codes, mut is_last, mut place) = (Vec::with_capacity(self.channels), false, 0);
        for (channel, used) in used.iter_mut().enumerate() {
            let length = rows.len() / self.width;
            let mut inputs: Vec<(Cow<str>, SessionInputValue)> = vec![
                ("token_emb".into(), Tensor::from_array(([1, length, self.width], rows))?.into()),
                (
                    "position_ids".into(),
                    Tensor::from_array(([1, length], (place..place + length as i64).collect::<Vec<_>>()))?.into(),
                ),
            ];
            inputs.extend(memory.into_iter().map(|(name, value)| (name.into(), value.into())));
            let states;
            (states, memory) = remember(self.frame.run(inputs)?)?;
            place += length as i64;
            if channel == 0 {
                let state = &states[..self.width];
                is_last = largest((0..self.text.shape[0]).map(|sign| dot(self.text.row(sign), state)))
                    == self.signs.speech_end;
            }
            let state = &states[states.len() - self.width..];
            let first = channel * self.codes;
            let scores = (first..first + self.codes).map(|code| dot(self.audio.row(code), state)).collect();
            let code = choose(scores, used, choice);
            used.add(code);
            codes.push(code as i64);
            rows = self.audio.row(first + code).to_vec();
        }
        Ok((codes, is_last))
    }
}

/// Splits what a model gives into the numbers for the next choice and its memory, named as it wants it back.
fn remember(outputs: ort::session::SessionOutputs) -> Result<(Vec<f32>, Memory)> {
    let layers = (outputs.len() - 1) / 2;
    let mut outputs = outputs.into_iter();
    let states = match outputs.next() {
        Some((_, states)) => states.try_extract_tensor::<f32>()?.1.to_vec(),
        None => Vec::new(),
    };
    let name = |at: usize| if at < layers { format!("past_k_{at}") } else { format!("past_v_{}", at - layers) };
    Ok((states, outputs.enumerate().map(|(at, (_, value))| (name(at), value)).collect()))
}

/// The codes a channel used in the last frames.
#[derive(Clone, Debug, Default)]
struct Used {
    order: VecDeque<usize>,
    times: HashMap<usize, usize>,
}

impl Used {
    fn add(&mut self, code: usize) {
        self.order.push_back(code);
        *self.times.entry(code).or_default() += 1;
        if self.order.len() > REMEMBERED
            && let Some(times) = self.order.pop_front().and_then(|old| self.times.get_mut(&old))
        {
            *times -= 1;
        }
    }
}

/// Chooses a code by its score.
fn choose(mut scores: Vec<f32>, used: &Used, choice: Choice) -> usize {
    for code in used.times.iter().filter(|(_, times)| **times > 0).map(|(code, _)| *code) {
        scores[code] = if scores[code] < 0.0 { scores[code] * choice.repeat } else { scores[code] / choice.repeat };
    }
    if choice.freedom <= 0.0 {
        return largest(scores);
    }
    let mut best: Vec<usize> = (0..scores.len()).collect();
    let most = choice.most.clamp(1, best.len());
    best.select_nth_unstable_by(most - 1, |a, b| scores[*b].total_cmp(&scores[*a]));
    best.truncate(most);
    best.sort_unstable_by(|a, b| scores[*b].total_cmp(&scores[*a]));
    let top = scores[best[0]];
    let mut chances: Vec<f32> = best.iter().map(|code| ((scores[*code] - top) / choice.freedom).exp()).collect();
    let all: f32 = chances.iter().sum();
    let mut before = 0.0;
    chances.retain(|chance| {
        let keep = before / all < choice.chance;
        before += chance;
        keep
    });
    let mut point = fastrand::f32() * chances.iter().sum::<f32>();
    for (code, chance) in best.iter().zip(&chances) {
        point -= chance;
        if point < 0.0 {
            return *code;
        }
    }
    best[chances.len() - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn likely_sounds_are_chosen_and_repeated_ones_held_back() {
        let still = Choice { freedom: 0.0, ..Choice::default() };
        let mut used = Used::default();
        assert_eq!(choose(vec![1.0, 1.1, 0.2], &used, still), 1);
        used.add(1);
        assert_eq!(choose(vec![1.0, 1.1, 0.2], &used, still), 0);
        for _ in 0..REMEMBERED {
            used.add(2);
        }
        assert_eq!(choose(vec![1.0, 1.1, 0.2], &used, still), 1);
        let free = Choice { most: 2, ..Choice::default() };
        assert!((0..200).all(|_| choose(vec![5.0, 5.0, 4.9, -9.0], &Used::default(), free) < 2));
        assert!((0..200).all(|_| choose(vec![9.0, 1.0, 1.0], &Used::default(), Choice::default()) == 0));
    }
}
