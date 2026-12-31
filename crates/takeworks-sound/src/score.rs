//! Background music written for one video.
//!
//! The mood decides the character. The seed decides key, tempo, chords, instrument and melody, so no
//! two videos share a tune, and the same video always sounds the same.

use std::f64::consts::TAU;

use serde::Deserialize;

use crate::{
    RATE, Result, Stop,
    moods::{Instrument, Mood, Rhythm},
    random::Random,
    signal::{Stereo, add, blurred, changes, in_room, loudness, peak, pitch, ramp, seconds, shape, sine},
};

/// Which music a video asked for.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Score {
    pub seed: u64,
    #[serde(default)]
    pub mood: Option<String>,
}

/// One note, `length` seconds long and then fading.
fn tone(instrument: Instrument, frequency: f64, length: f64) -> Vec<f64> {
    let wave = |harmonic: f64, t: f64| sine(harmonic * frequency, t);
    let sample = |t: f64| match instrument {
        Instrument::Keys => {
            let bend = 1.1 * (-t * 5.0).exp() * wave(1.0, t);
            (TAU * frequency * t + bend).sin() * (-t * 1.7).exp() + 0.12 * wave(4.0, t) * (-t * 9.0).exp()
        }
        Instrument::Bell => {
            let bend = 1.4 * (-t * 3.0).exp() * wave(3.5, t);
            (TAU * frequency * t + bend).sin() * (-t * 1.9).exp() * 0.8
        }
        Instrument::Marimba => wave(1.0, t) * (-t * 6.5).exp() + 0.35 * wave(3.93, t) * (-t * 22.0).exp(),
        Instrument::Guitar => {
            (1..9).map(f64::from).map(|h| wave(h, t) / h.powf(1.35) * (-t * (1.6 + 0.85 * h)).exp()).sum()
        }
        Instrument::Strings => {
            let vibrato = 0.5 * sine(5.1, t);
            let bowed: f64 =
                (1..7).map(f64::from).map(|h| (h * TAU * frequency * t + vibrato).sin() / h.powf(1.5)).sum();
            bowed * (t / 0.07).clamp(0.0, 1.0) * ((length + 0.3 - t) / 0.3).clamp(0.0, 1.0) * 0.55
        }
        Instrument::Pluck => (1..7).map(f64::from).map(|h| wave(h, t) / h * (-t * (4.0 + 2.2 * h)).exp()).sum(),
    };
    let ringing = if matches!(instrument, Instrument::Bell | Instrument::Keys) { 1.6 } else { 0.5 };
    let mut sound: Vec<f64> = seconds(length + ringing).map(|t| sample(t) * (t / 0.004).clamp(0.0, 1.0)).collect();
    let fade = ((0.05 * RATE) as usize).min(sound.len());
    let start = sound.len() - fade;
    sound[start..].iter_mut().zip(ramp(1.0, 0.0, fade)).for_each(|(sample, gain)| *sample *= gain);
    sound
}

/// The sounds of the drums.
struct Drums {
    kick: Vec<f64>,
    snare: Vec<f64>,
    rim: Vec<f64>,
    hat: Vec<f64>,
}

impl Drums {
    fn new(random: &mut Random) -> Self {
        let kick = |t: f64| (TAU * (46.0 * t + 3.0 * (1.0 - (-t * 32.0).exp()))).sin() * (-t * 10.0).exp();
        let noise = random.normals((0.25 * RATE) as usize);
        let noise: Vec<f64> = noise.iter().zip(blurred(&noise, 9)).map(|(sample, low)| sample - low).collect();
        let snare = |(s, t): (&f64, f64)| s * (-t * 20.0).exp() * 0.35 + sine(190.0, t) * (-t * 26.0).exp() * 0.5;
        Self {
            kick: seconds(0.35).map(kick).collect(),
            snare: noise.iter().zip(seconds(0.25)).map(snare).collect(),
            rim: seconds(0.25).map(|t| sine(820.0, t) * (-t * 70.0).exp() * 0.5).collect(),
            hat: changes(&noise).iter().zip(seconds(0.25)).map(|(s, t)| s * (-t * 85.0).exp() * 0.3).collect(),
        }
    }

    /// One bar. `step` is a sixteenth of it.
    fn play(&self, to: &mut Stereo, begin: f64, step: f64, rhythm: &Rhythm, swing: f64) {
        for (line, gain, side) in [(rhythm.kick, 0.3, 0.0), (rhythm.snare, 0.16, 0.0), (rhythm.hat, 0.1, 0.25)] {
            for (i, hit) in line.chars().enumerate().filter(|(_, hit)| *hit != '.') {
                let sound = match hit {
                    's' => &self.snare,
                    'r' => &self.rim,
                    _ if side > 0.0 => &self.hat,
                    _ => &self.kick,
                };
                let late = if i % 4 == 2 { swing * 2.0 } else { 0.0 };
                let gain = if i % 4 == 0 { gain } else { gain * 0.75 };
                put(to, begin + (i as f64 + late) * step, sound, gain, side);
            }
        }
    }
}

/// Adds a sound. `side` goes from -1, left, to 1, right.
fn put(to: &mut Stereo, at: f64, sound: &[f64], gain: f64, side: f64) {
    add(to, at, sound, gain, (1.0 + side) / 2.0);
}

/// A note of the melody: the step of the bar it is on, of 8, and which note of the chord it is.
type Step = (usize, usize);

/// The melody of most bars, and the one of every fourth.
fn melodies(busy: f64, random: &mut Random) -> (Vec<Step>, Vec<Step>) {
    let count = (busy * 7.0).round_ties_even().max(1.0) as usize;
    let mut first = vec![(0, 0)];
    for step in random.choose(7, count) {
        first.push((step + 1, random.integer(0, 5) as usize));
    }
    let second = first.iter().map(|(step, note)| (*step, (note + random.integer(1, 3) as usize) % 5)).collect();
    (first, second)
}

/// Moves every voice of the chord as little as possible.
fn lead_voices(held: &[i32], chord: &[i32]) -> Vec<i32> {
    let last = held.last().copied().unwrap_or(60);
    let nearest = |(i, note): (usize, &i32)| {
        let before = held.get(i).copied().unwrap_or(last + 3);
        [0, 12, 24].map(|up| note + up).into_iter().min_by_key(|note| (note - before).abs()).unwrap_or(*note)
    };
    chord.iter().enumerate().map(nearest).collect()
}

/// A composed piece of built-in music with its exact deterministic beat grid.
#[derive(Debug, Clone, PartialEq)]
pub struct ComposedTrack {
    /// Mood name used to compose it.
    pub mood: &'static str,
    /// Tempo in beats per minute.
    pub bpm: f64,
    /// Seconds per beat.
    pub beat: f64,
    /// Exact time of every beat, in seconds.
    pub beats: Vec<f64>,
    /// Exact times where drums enter or return after a rest bar.
    pub drops: Vec<f64>,
    /// Length in seconds.
    pub duration: f64,
}

/// Writes a composed piece of built-in music to `target` (stereo 48 kHz WAV) and returns its
/// exact beat grid so beat-cut montages never have to guess its tempo.
pub fn compose_track(
    duration: f64,
    seed: u64,
    mood: Option<&str>,
    target: &std::path::Path,
    stop: &Stop,
) -> Result<ComposedTrack> {
    let mood_spec = Mood::find(mood, seed);
    let mut probe = Random::new(seed);
    let bpm = probe.between(mood_spec.tempo.0, mood_spec.tempo.1);
    let beat = 60.0 / bpm;
    let bar = beat * 4.0;
    let bars = (duration / bar).ceil() as usize;
    let last = ((duration - 2.2) / bar).floor().max(1.0) as usize;
    let mut beats = Vec::new();
    let mut k = 0usize;
    while (k as f64) * beat < duration + 1e-6 {
        beats.push(k as f64 * beat);
        k += 1;
    }
    let mut drops = Vec::new();
    let mut was_loud = false;
    for b in 0..bars.min(last + 1) {
        let part = (b as f64 / (bars as f64 * 0.25).max(2.0)).min(1.0);
        let is_end = b == last;
        let is_rest = !is_end && bars > 9 && b % 8 == 7;
        let is_loud = !is_end && part >= 0.5 && !is_rest;
        if is_loud && !was_loud {
            drops.push(b as f64 * bar);
        }
        was_loud = is_loud;
    }
    let score = Score { seed, mood: Some(mood_spec.name.to_owned()) };
    let stereo = compose(duration, &score, stop)?;
    crate::wav::write_stereo(target, &stereo)?;
    Ok(ComposedTrack { mood: mood_spec.name, bpm, beat, beats, drops, duration })
}

/// Music for `duration` seconds. Its loudest moment is 1.
pub(crate) fn compose(duration: f64, score: &Score, stop: &Stop) -> Result<Stereo> {
    let mood = Mood::find(score.mood.as_deref(), score.seed);
    // the order of everything that is drawn from here on decides the tune
    let mut random = Random::new(score.seed);
    let beat = 60.0 / random.between(mood.tempo.0, mood.tempo.1);
    let bar = beat * 4.0;
    let root = random.integer(43, 55) as i32;
    let road = mood.roads[random.integer(0, mood.roads.len() as u32) as usize];
    let lead = mood.leads[random.integer(0, mood.leads.len() as u32) as usize];
    let note = |step: i32| root + 12 * step.div_euclid(7) + mood.scale[step.rem_euclid(7) as usize];
    let (first, second) = melodies(mood.busy, &mut random);
    let drums = Drums::new(&mut random);

    let count = (duration * RATE) as usize;
    // some of it is heard in a room
    let (mut wet, mut dry) = (vec![[0.0; 2]; count], vec![[0.0; 2]; count]);
    let bars = (duration / bar).ceil() as usize;
    let last = ((duration - 2.2) / bar).floor().max(1.0) as usize;
    let mut held = [0, 2, 4].map(|step| note(step) + 12).to_vec();
    for k in 0..bars.min(last + 1) {
        stop.check()?;
        let begin = k as f64 * bar;
        let is_end = k == last;
        let step = if is_end { 0 } else { road[k % 4] };
        // grows over the first quarter
        let part = (k as f64 / (bars as f64 * 0.25).max(2.0)).min(1.0);
        // takes a breath in every eighth bar
        let is_rest = !is_end && bars > 9 && k % 8 == 7;

        let mut chord = vec![note(step), note(step + 2), note(step + 4)];
        if mood.has_sevenths && !is_end {
            chord.push(note(step + 6));
        }
        held = lead_voices(&held, &chord);
        let length = bar + 1.4;
        for (i, held) in held.iter().enumerate() {
            for side in [-0.5, 0.5] {
                // both sides are slightly out of tune, which makes it wide
                let turn = TAU * pitch(*held) * (1.0 + side * 0.0022);
                let phase = random.below(6.0);
                let sound: Vec<f64> = seconds(length)
                    .map(|t| {
                        let swell = (t / 0.8).clamp(0.0, 1.0) * ((length - t) / 1.3).clamp(0.0, 1.0);
                        let w = turn * t + phase;
                        swell * (w.sin() + 0.3 * (2.0 * w).sin() + 0.1 * (3.0 * w).sin())
                    })
                    .collect();
                put(&mut wet, begin, &sound, 0.07 * mood.chords, side + (i as f64 - 1.0) * 0.1);
            }
        }

        let low = if note(step) - 12 >= 33 { note(step) - 12 } else { note(step) };
        let (beats, length) = if is_end { (&[0.0][..], 3.6) } else { (mood.rhythm.bass, mood.rhythm.bass_length) };
        let length = beat * length;
        let end = ((length * RATE) as usize).saturating_sub(1) as f64 / RATE;
        let bass: Vec<f64> = seconds(length)
            .map(|t| {
                let wave = sine(pitch(low), t) + 0.35 * sine(2.0 * pitch(low), t);
                wave * (-t * 0.9).exp() * (t / 0.012).clamp(0.0, 1.0) * ((end - t) / 0.05).clamp(0.0, 1.0)
            })
            .collect();
        for at in beats {
            put(&mut dry, begin + at * beat, &bass, 0.17, 0.0);
        }

        if is_end {
            let lead = if lead == Instrument::Strings { Instrument::Keys } else { lead };
            for (i, step) in [0, 2, 4].into_iter().enumerate() {
                let i = i as f64;
                put(&mut wet, begin + i * 0.06, &tone(lead, pitch(note(step) + 12), bar), 0.13, (i - 1.0) * 0.3);
            }
            break;
        }
        for &(at, place) in if k % 4 == 3 { &second } else { &first } {
            if (is_rest && at > 3) || (part < 0.5 && at % 2 == 1) {
                continue;
            }
            let sound = tone(lead, pitch(note(step + [0, 2, 4, 7, 9][place]) + 12), beat * 0.5);
            let late = if at % 2 == 1 { mood.swing } else { 0.0 };
            let accent = if at % 4 == 0 { 0.15 } else { 0.11 };
            let gain = accent * (0.75 + 0.25 * part);
            let side = 0.35 * (at as f64 * 1.9 + place as f64).sin();
            put(&mut wet, begin + (at as f64 + late) * beat / 2.0, &sound, gain, side);
        }
        if part >= 0.5 && !is_rest {
            drums.play(&mut dry, begin, beat / 4.0, &mood.rhythm, mood.swing);
        }
    }

    stop.check()?;
    let room = random.normal_pairs((1.9 * RATE) as usize);
    let room = room.into_iter().zip(seconds(1.9)).map(|(s, t)| s.map(|s| s * (-t * 3.2).exp())).collect();
    let echo = in_room(&wet, &room);
    let level = 0.45 * loudness(&wet) / loudness(&echo).max(1e-9);
    let mut music = wet;
    for ((music, echo), dry) in music.iter_mut().zip(echo).zip(dry) {
        for side in 0..2 {
            music[side] += echo[side] * level + dry[side];
        }
    }
    let fade = [(0.0, 0.0), (0.4, 1.0), ((duration - 1.6).max(0.5), 1.0), ((duration - 0.1).max(0.6), 0.0)];
    shape(&mut music, &fade);
    let gain = 1.0 / peak(&music).max(1e-9);
    music.iter_mut().flatten().for_each(|sample| *sample *= gain);
    Ok(music)
}
