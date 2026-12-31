//! Measures the beat of a song: how fast it is, where the first beat falls, and where it drops.
//!
//! The pictures of a video are cut to these numbers, and they are stored next to every song.

use std::{f64::consts::TAU, path::Path};

use serde::{Deserialize, Serialize};
use takeworks_programs::{Run, arguments};

use crate::{
    Error, Result, Stop,
    beat::round,
    program::decode,
    signal::{blurred, changes},
};

const SONG_RATE: u32 = 11_025;
/// Samples in one step of the analysis, about 5 ms.
const STEP: usize = 55;
const STEPS: f64 = SONG_RATE as f64 / STEP as f64;
/// Only this many seconds of a song are used.
const LONGEST: &str = "420";
const SHORTEST: usize = 20;
/// Steps between two drum hits, at least.
const APART: usize = 30;
/// Beats a minute.
const SLOWEST: f64 = 80.0;
const FASTEST: f64 = 170.0;

/// The beat of a song. Seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SongBeat {
    /// Length of the song.
    pub duration: f64,
    /// Time between two beats.
    #[serde(rename = "P")]
    pub beat: f64,
    /// Time of the first beat.
    #[serde(rename = "head")]
    pub first_beat: f64,
    /// Beats a minute.
    pub bpm: f64,
    /// The best drop.
    pub drop_at: f64,
    /// Up to five drops, in order.
    pub drop_points: Vec<f64>,
    /// How clear the beat is, from 0 to 1.
    pub clear: f64,
}

/// Writes a copy of a song that every video can use, without its tags and cover.
pub fn convert(source: &Path, target: &Path, stop: &Stop) -> Result<()> {
    let mut words = arguments!["-i", source, "-vn", "-map_metadata", "-1", "-ar", "48000", "-ac", "2"];
    words.extend(arguments!["-c:a", "aac", "-b:a", "256k", "-f", "mp4", target]);
    match Run::ffmpeg(words).wait(stop) {
        Err(takeworks_programs::Error::Failed { .. }) => Err(Error::UnreadableSong),
        done => Ok(done.map(drop)?),
    }
}

/// A song as samples: only its bass, and everything.
struct Song {
    bass: Vec<f32>,
    full: Vec<f32>,
}

/// Measures the beat of a song file.
pub fn measure(file: &Path, stop: &Stop) -> Result<SongBeat> {
    let read = |filter| {
        let sound = decode(stop, file, &["-t", LONGEST], (1, SONG_RATE), Some(filter));
        sound.map_err(|e| if matches!(e, Error::Program(_)) { Error::UnreadableSong } else { e })
    };
    let song = Song { bass: read("lowpass=f=150,lowpass=f=150")?, full: read("anull")? };
    song.beat()
}

impl Song {
    fn beat(&self) -> Result<SongBeat> {
        let steps = (self.bass.len().min(self.full.len()) / STEP).saturating_sub(4);
        if self.full.len().min(self.bass.len()) < SHORTEST * SONG_RATE as usize {
            return Err(Error::UnreadableSong);
        }
        let bass = blurred(&loudness(&self.bass, steps), 4);
        let rise: Vec<f64> = changes(&bass).into_iter().map(|change| change.max(0.0)).collect();
        let hits = hits(&rise);
        if hits.len() < 12 {
            return Err(Error::NoClearBeat);
        }
        let hits: Vec<(f64, f64)> = hits.into_iter().map(|i| (i as f64 / STEPS, rise[i].sqrt())).collect();
        let (beat, first) = grid(&hits);
        let duration = self.full.len() as f64 / f64::from(SONG_RATE);
        let beats: Vec<f64> =
            (0..((duration - first) / beat).max(0.0) as usize).map(|i| first + beat * i as f64).collect();
        let drops = drops(&beats, beat, duration, &Energy::of(&bass));
        let Some(best) = drops.first() else { return Err(Error::NoClearBeat) };
        let mut points: Vec<f64> = drops.iter().map(|at| round(*at, 3)).collect();
        points.sort_by(f64::total_cmp);
        Ok(SongBeat {
            duration: round(duration, 2),
            beat: round(beat, 5),
            first_beat: round(first, 4),
            bpm: round(60.0 / beat, 2),
            drop_at: round(*best, 3),
            drop_points: points,
            clear: round(fit(&hits, beat), 3),
        })
    }
}

fn loudness(sound: &[f32], steps: usize) -> Vec<f64> {
    let level = |part: &[f32; STEP]| (part.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / STEP as f64).sqrt();
    sound.as_chunks::<STEP>().0.iter().take(steps).map(level).collect()
}

/// Where the bass jumps up.
fn hits(rise: &[f64]) -> Vec<usize> {
    let count = rise.len() as f64;
    let average = rise.iter().sum::<f64>() / count;
    let spread = (rise.iter().map(|x| (x - average).powi(2)).sum::<f64>() / count).sqrt();
    let mut hits: Vec<usize> = Vec::new();
    for i in 2..rise.len().saturating_sub(2) {
        let is_top = rise[i - 2..=i + 2].iter().all(|near| *near <= rise[i]);
        if rise[i] <= average + spread || !is_top {
            continue;
        }
        match hits.last_mut() {
            // of two hits close together the stronger one counts
            Some(last) if i - *last < APART => {
                if rise[i] > rise[*last] {
                    *last = i;
                }
            }
            _ => hits.push(i),
        }
    }
    hits
}

/// How well the hits fall on a grid with this spacing, as a circle: its strength and its angle.
fn circle(hits: &[(f64, f64)], beat: f64) -> (f64, f64) {
    let (mut x, mut y) = (0.0, 0.0);
    for (time, strength) in hits {
        let (sin, cos) = (TAU * time / beat).sin_cos();
        x += strength * cos;
        y += strength * sin;
    }
    (x.hypot(y), y.atan2(x))
}

fn fit(hits: &[(f64, f64)], beat: f64) -> f64 {
    circle(hits, beat).0 / hits.iter().map(|(_, strength)| strength).sum::<f64>()
}

/// The time between two beats, and the first beat.
fn grid(hits: &[(f64, f64)]) -> (f64, f64) {
    const FINE: f64 = 0.000_02;
    let (shortest, longest) = (60.0 / FASTEST, 60.0 / SLOWEST);
    let mut beat = shortest;
    let mut best = f64::NEG_INFINITY;
    for i in 0..((longest - shortest) / FINE).ceil() as usize {
        let candidate = shortest + i as f64 * FINE;
        let score = fit(hits, candidate) * (1.0 + 0.25 * fit(hits, candidate / 2.0));
        if score > best {
            (beat, best) = (candidate, score);
        }
    }
    let mut first = 0.0;
    for _ in 0..4 {
        first = circle(hits, beat).1 / TAU * beat;
        let place = |time: f64| ((time - first) / beat).round_ties_even();
        let near: Vec<(f64, f64, f64)> = hits
            .iter()
            .map(|(time, strength)| (place(*time), *time, strength * strength))
            .filter(|(k, time, _)| (time - first - k * beat).abs() < beat * 0.16)
            .collect();
        if near.len() < 8 {
            break;
        }
        // a straight line through the hits, the strong ones counting more
        let weight: f64 = near.iter().map(|(.., w)| w).sum();
        let mean_place = near.iter().map(|(k, _, w)| k * w).sum::<f64>() / weight;
        let mean_time = near.iter().map(|(_, t, w)| t * w).sum::<f64>() / weight;
        let along: f64 = near.iter().map(|(k, t, w)| w * (k - mean_place) * (t - mean_time)).sum();
        let across: f64 = near.iter().map(|(k, _, w)| w * (k - mean_place).powi(2)).sum();
        if across <= 0.0 {
            break;
        }
        beat = along / across;
        first = mean_time - beat * mean_place;
    }
    (beat, first.rem_euclid(beat))
}

/// Average energy between any two moments.
struct Energy(Vec<f64>);

impl Energy {
    fn of(levels: &[f64]) -> Self {
        let mut sum = 0.0;
        let sums = levels.iter().map(|level| {
            sum += level * level;
            sum
        });
        Self(std::iter::once(0.0).chain(sums).collect())
    }

    fn between(&self, from: f64, to: f64) -> f64 {
        let at = |time: f64| self.0[((time * STEPS).max(0.0) as usize).min(self.0.len() - 1)];
        (at(to) - at(from)) / ((to - from) * STEPS).max(1.0)
    }
}

/// Beats after which the bass is much stronger than before, and stays. The best one first.
fn drops(beats: &[f64], beat: f64, duration: f64, bass: &Energy) -> Vec<f64> {
    let after: Vec<f64> = beats.iter().map(|t| bass.between(*t, t + 8.0 * beat)).collect();
    let high = percentile(&after, 0.95);
    let score = |(t, after): (&f64, &f64)| {
        if !(*t > 12.0 && *t < duration - 14.0) || high <= 0.0 {
            return -9.0;
        }
        let long = (after + high * 0.01) / (bass.between(t - 4.0 * beat, t - 0.03) + high * 0.01);
        let short =
            (bass.between(*t, t + 0.5 * beat) + high * 0.02) / (bass.between(t - 0.5 * beat, t - 0.02) + high * 0.02);
        long.ln() * (after / high).clamp(0.0, 1.0) + 0.8 * short.ln() * 0.5
    };
    let mut scored: Vec<(f64, f64)> = beats.iter().copied().zip(beats.iter().zip(&after).map(score)).collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut chosen: Vec<f64> = Vec::new();
    for (time, score) in &scored {
        if *score < 0.0 || chosen.len() == 5 {
            break;
        }
        if chosen.iter().all(|other| (time - other).abs() > 9.0) {
            chosen.push(*time);
        }
    }
    if chosen.is_empty() { scored.first().map(|(time, _)| *time).into_iter().collect() } else { chosen }
}

fn percentile(values: &[f64], share: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let place = share * sorted.len().saturating_sub(1) as f64;
    let (below, above) = (place.floor() as usize, place.ceil() as usize);
    match (sorted.get(below), sorted.get(above)) {
        (Some(a), Some(b)) => a + (b - a) * (place - place.floor()),
        _ => 0.0,
    }
}
