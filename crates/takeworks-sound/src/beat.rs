//! Music with a beat: soft under the voice, building up, cut off where the last sentence begins, a
//! short silence, and then the drop.

use serde::Serialize;

use crate::{
    RATE, Result, Stop,
    random::Random,
    signal::{Stereo, add, blurred, changes, ease, in_room, peak, pitch, ramp, seconds, shape, sine},
};

/// Seconds between two beats of the app's own music: 100 a minute.
pub(crate) const BEAT: f64 = 0.6;
const CHORDS: [[i32; 6]; 4] =
    [[33, 45, 52, 57, 60, 64], [29, 41, 48, 57, 60, 65], [36, 48, 55, 60, 64, 67], [31, 43, 50, 59, 62, 67]];

/// Where the beat of a video falls. Written to `beats.json`, so the pictures can follow it. Seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub(crate) struct Beats {
    /// Between two beats.
    #[serde(rename = "P")]
    pub beat: f64,
    /// The drop.
    pub drop_at: f64,
    /// How many beats are hit hard after it.
    pub hits: u32,
    /// Where the last sentence begins.
    pub peak_at: f64,
    /// Where the voice ends.
    pub ended: f64,
}

pub(crate) fn round(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

impl Beats {
    /// `is_on_grid`: the sentences were placed on the beat, counted from second 0. A recorded voice is
    /// not, so its beat is counted back from the drop.
    pub fn plan((peak_at, ended): (f64, f64), duration: f64, is_on_grid: bool, beat: f64) -> Self {
        let drop_at = if is_on_grid { ((ended + 0.42) / beat).ceil() * beat } else { ended + 0.55 };
        let hits = ((duration - drop_at - 3.2) / beat).floor().clamp(0.0, 8.0) as u32;
        Self {
            beat,
            drop_at: round(drop_at, 3),
            hits: if hits >= 4 { hits } else { 0 },
            peak_at: round(peak_at, 3),
            ended: round(ended, 3),
        }
    }
}

/// The app's own music for these beats.
pub(crate) fn beat_music(duration: f64, beats: &Beats, random: &mut Random, stop: &Stop) -> Result<Stereo> {
    let count = (duration * RATE) as usize;
    let silence = || vec![[0.0; 2]; count];
    let (mut chords, mut notes, mut drums) = (silence(), silence(), silence());
    let Beats { drop_at: drop, peak_at, ended, .. } = *beats;
    let hits = f64::from(beats.hits);
    let bar = BEAT * 8.0;
    // the bars are counted back from the drop
    let first = drop - (drop / bar).ceil() * bar;

    for k in 0.. {
        stop.check()?;
        let begin = first + f64::from(k) * bar;
        if begin >= duration {
            break;
        }
        let chord = CHORDS[k as usize % 4];
        add_chord(&mut chords, chord, (begin, begin + bar), random);
        for (i, place) in [Some(3), None, Some(4), None, Some(5), None, Some(4), Some(3)].into_iter().enumerate() {
            let at = begin + i as f64 * BEAT;
            // more notes in the second half
            if (place.is_none() && at < peak_at * 0.5) || at < 0.1 || at > duration - 2.5 {
                continue;
            }
            let frequency = pitch(chord[place.unwrap_or(5)] + 12);
            let sound: Vec<f64> = seconds(3.0).map(|t| plucked(frequency, t)).collect();
            let right = 0.5 + 0.2 * (i as f64 * 1.7 + f64::from(k)).sin();
            add(&mut notes, at, &sound, if i % 2 == 1 { 0.16 } else { 0.22 }, right);
        }
    }

    let room: Stereo = random
        .normal_pairs((2.2 * RATE) as usize)
        .into_iter()
        .zip(seconds(2.2))
        .map(|(s, t)| s.map(|s| s * (-t * 2.8).exp()))
        .collect();
    let mut music = under_the_voice(&chords, &notes, &room);
    let loudness = [
        (0.0, 0.0),
        (0.6, 0.4),
        (peak_at * 0.35, 0.6),
        (peak_at * 0.75, 1.0),
        ((peak_at - 0.3).max(peak_at * 0.8), 1.5),
        (peak_at + 0.06, 0.16),
        (ended.max(peak_at + 0.2), 0.1),
        (drop - 0.3, 0.0),
        (drop, 0.0),
        (drop + 0.02, 2.1),
        (drop + hits * BEAT, 2.1),
        (drop + hits * BEAT + 1.2, 1.5),
        (duration - 0.1, 0.0),
    ];
    shape(&mut music, &loudness);
    stop.check()?;

    let kit = Kit::new(random);
    build_up(&mut drums, &kit, first, peak_at);
    let rise = (2.4_f64.min(peak_at * 0.3) * RATE) as usize;
    let wind = blurred(&random.normals(rise), 5);
    let wind: Vec<f64> = wind.into_iter().zip(ramp(0.0, 1.0, rise)).map(|(s, gain)| s * gain.powi(3)).collect();
    let from = (peak_at * RATE) as i64 - rise as i64;
    add(&mut drums, from as f64 / RATE, &wind, 0.13, 0.5);

    let fall = |t: f64| sine(1.0, 36.0 * t + 5.0 * (1.0 - (-t * 14.0).exp())) * (-t * 1.9).exp();
    add(&mut drums, drop, &seconds(2.6).map(fall).collect::<Vec<_>>(), 0.75, 0.5);
    let dust: Vec<f64> = random
        .normals((2.6 * RATE) as usize)
        .into_iter()
        .zip(seconds(2.6))
        .map(|(s, t)| s * (-t * 3.2).exp())
        .collect();
    add(&mut drums, drop, &dust, 0.07, 0.5);
    after_the_drop(&mut drums, &kit, drop, beats.hits);

    stop.check()?;
    let echo = in_room(&drums, &room);
    let gain = peak(&drums) / peak(&echo).max(1e-9) * 0.1;
    drums.iter_mut().flatten().zip(echo.iter().flatten()).for_each(|(sample, echo)| *sample += echo * gain);
    shape(&mut drums, &[(0.0, 1.0), (duration - 1.5, 1.0), (duration - 0.1, 0.0)]);
    music.iter_mut().flatten().zip(drums.iter().flatten()).for_each(|(sample, drum)| *sample += drum);
    Ok(music)
}

/// Holds a chord over one bar, and a little into the next.
fn add_chord(to: &mut Stereo, chord: [i32; 6], (begin, end): (f64, f64), random: &mut Random) {
    let from = ((begin - 0.5) * RATE).max(0.0) as usize;
    let last = (((end + 0.7) * RATE).max(0.0) as usize).min(to.len());
    for (voice, note) in chord.into_iter().enumerate() {
        let gain = if voice < 2 { 0.15 } else { 0.06 };
        for side in 0..2 {
            let frequency = pitch(note) * (1.0 + if side == 1 { 0.0011 } else { -0.0011 });
            let phase = random.below(6.0);
            for (i, sample) in to.get_mut(from..last).into_iter().flatten().enumerate() {
                let time = (from + i) as f64 / RATE;
                let swell = (time - begin + 0.5).clamp(0.0, 1.0) * ((end + 0.7 - time) / 1.2).clamp(0.0, 1.0);
                let wave = std::f64::consts::TAU * frequency * time + phase;
                let tone = wave.sin() + 0.3 * (2.0 * wave).sin() + 0.1 * (3.0 * wave).sin();
                sample[side] += ease(swell) * tone * gain;
            }
        }
    }
}

fn plucked(frequency: f64, t: f64) -> f64 {
    let overtones = [(1.0, 1.0), (2.0, 0.4), (3.0, 0.16), (4.0, 0.07)];
    let tone = overtones.iter().map(|(h, gain)| gain * sine(frequency * h, t) * (-t * (1.3 + h * 0.9)).exp());
    tone.sum::<f64>() * (t / 0.006).clamp(0.0, 1.0)
}

/// Chords and notes together, with the room around the notes.
fn under_the_voice(chords: &Stereo, notes: &Stereo, room: &Stereo) -> Stereo {
    let echo = in_room(notes, room);
    let wet = peak(notes) / peak(&echo).max(1e-9) * 0.5;
    let notes: Stereo =
        notes.iter().zip(&echo).map(|(dry, echo)| [0, 1].map(|side| dry[side] * 0.75 + echo[side] * wet)).collect();
    let (chord_gain, note_gain) = (0.75 / peak(chords).max(1e-9), 0.55 / peak(&notes).max(1e-9));
    let mut music: Stereo =
        chords.iter().zip(&notes).map(|(a, b)| [0, 1].map(|side| a[side] * chord_gain + b[side] * note_gain)).collect();
    let gain = 0.34 / peak(&music).max(1e-9);
    music.iter_mut().flatten().for_each(|sample| *sample *= gain);
    music
}

struct Kit {
    kick: Vec<f64>,
    snare: Vec<f64>,
    hat: Vec<f64>,
}

impl Kit {
    fn new(random: &mut Random) -> Self {
        let time = || seconds(0.5);
        let kick = |t: f64| {
            sine(1.0, 47.0 * t + 3.4 * (1.0 - (-t * 30.0).exp())) * (-t * 8.0).exp() * (t / 0.002).clamp(0.0, 1.0)
        };
        let noise = random.normals(time().count());
        let noise: Vec<f64> = noise.iter().zip(blurred(&noise, 12)).map(|(sample, low)| sample - low).collect();
        let snare =
            |(t, noise): (f64, &f64)| noise * (-t * 17.0).exp() * 0.5 + sine(185.0, t) * (-t * 24.0).exp() * 0.5;
        let hat = |(t, change): (f64, f64)| change * (-t * 75.0).exp() * 0.5;
        Self {
            kick: time().map(kick).collect(),
            snare: time().zip(&noise).map(snare).collect(),
            hat: time().zip(changes(&noise)).map(hat).collect(),
        }
    }
}

/// Few low beats at first, then one on every beat.
fn build_up(drums: &mut Stereo, kit: &Kit, first: f64, peak_at: f64) {
    let mut i = ((peak_at * 0.42 - first) / BEAT).ceil();
    loop {
        let at = first + i * BEAT;
        if at >= peak_at - 0.25 {
            return;
        }
        let progress = (at - peak_at * 0.42) / (peak_at * 0.58).max(1.0);
        if i % 2.0 == 0.0 || progress > 0.55 {
            add(drums, at, &kit.kick, 0.16 + 0.3 * progress, 0.5);
        }
        if progress > 0.55 {
            add(drums, at + BEAT / 2.0, &kit.hat, 0.05 + 0.06 * progress, 0.62);
        }
        i += 1.0;
    }
}

fn after_the_drop(drums: &mut Stereo, kit: &Kit, drop: f64, hits: u32) {
    for i in 0..=hits {
        let at = drop + f64::from(i) * BEAT;
        add(drums, at, &kit.kick, 0.85, 0.5);
        if i == hits {
            return;
        }
        if i % 2 == 1 {
            add(drums, at, &kit.snare, 0.42, 0.5);
        }
        add(drums, at, &kit.hat, 0.1, 0.4);
        add(drums, at + BEAT / 2.0, &kit.hat, 0.15, 0.62);
        let frequency = pitch(CHORDS[(i / 4) as usize % 4][0] + 12);
        let bass = |t: f64| {
            (2.0 * sine(frequency, t)).tanh()
                * (-t * 2.5).exp()
                * (t / 0.01).clamp(0.0, 1.0)
                * ((BEAT - t) / 0.03).clamp(0.0, 1.0)
        };
        add(drums, at, &seconds(BEAT).map(bass).collect::<Vec<_>>(), 0.2, 0.5);
    }
}
