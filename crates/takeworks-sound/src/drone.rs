//! The quiet chords under videos that have no other music.

use crate::{
    RATE, Result, Stop,
    random::Random,
    signal::{Stereo, along, ease, peak, pitch},
};

const CHORDS: [[i32; 5]; 4] = [[33, 45, 52, 57, 60], [29, 41, 53, 57, 60], [38, 50, 53, 57, 62], [28, 40, 52, 56, 59]];
/// Seconds each chord takes.
const CHORD: f64 = 7.2;
const PEAK: f64 = 0.3;

/// Chords for `duration` seconds, fading out at the end.
pub(crate) fn drone(duration: f64, random: &mut Random, stop: &Stop) -> Result<Stereo> {
    let count = (duration * RATE) as usize;
    let mut music = vec![[0.0; 2]; count];
    for k in 0..(duration / CHORD) as usize + 2 {
        stop.check()?;
        let begin = k as f64 * CHORD;
        let from = ((begin - 1.5) * RATE).max(0.0) as usize;
        let to = (((begin + CHORD + 2.0) * RATE) as usize).min(count);
        if from >= to {
            continue;
        }
        for (voice, note) in CHORDS[k % 4].into_iter().enumerate() {
            let gain = if voice < 2 { 0.16 } else { 0.07 };
            for side in 0..2 {
                // both sides are slightly out of tune, which makes it wide
                let frequency = pitch(note) * (1.0 + if side == 1 { 0.0014 } else { -0.0014 });
                let phase = random.below(6.0);
                for (i, sample) in music[from..to].iter_mut().enumerate() {
                    let time = (from + i) as f64 / RATE;
                    let swell = ((time - begin + 1.5) / 3.0).clamp(0.0, 1.0)
                        * ((begin + CHORD + 2.0 - time) / 3.5).clamp(0.0, 1.0);
                    let wave = std::f64::consts::TAU * frequency * time + phase;
                    let tone = wave.sin() + 0.35 * (2.0 * wave).sin() + 0.12 * (3.0 * wave).sin();
                    sample[side] += ease(swell) * tone * gain;
                }
            }
        }
    }
    let fade = [(0.0, 1.0), (duration - 2.6, 1.0), (duration - 0.2, 0.0)];
    for (i, sample) in music.iter_mut().enumerate() {
        let time = i as f64 / RATE;
        let gain = (0.8 + 0.2 * (std::f64::consts::TAU * time / 9.0).sin()) * along(&fade, time);
        *sample = sample.map(|s| s * gain);
    }
    let gain = PEAK / peak(&music).max(1e-9);
    music.iter_mut().flatten().for_each(|sample| *sample *= gain);
    Ok(music)
}
