//! Estimates the beat period.

use realfft::{RealFftPlanner, num_complex::Complex};

use crate::{onset::FRAME_RATE, stats};

const MIN_BPM: f64 = 65.0;
const MAX_BPM: f64 = 185.0;

/// Tempos near this are preferred when several fit equally well.
const TYPICAL_BPM: f64 = 118.0;

/// Autocorrelation often locks onto one of these fractions of the true tempo.
const RELATED_TEMPOS: [f64; 5] = [1.0, 2.0 / 3.0, 3.0 / 4.0, 4.0 / 3.0, 3.0 / 2.0];

/// Returns the tempo, in beats per minute, that best lines up with the onsets.
pub(crate) fn estimate(strength: &[f64]) -> f64 {
    let average = stats::mean(strength);
    let centered: Vec<f64> = strength.iter().map(|s| s - average).collect();
    let rough = rough_tempo(&centered);
    RELATED_TEMPOS
        .iter()
        .map(|ratio| rough * ratio)
        .filter(|bpm| (MIN_BPM..=MAX_BPM).contains(bpm))
        .map(|bpm| refine(&centered, bpm))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(rough, |(_, bpm)| bpm)
}

fn preference(bpm: f64) -> f64 {
    (-0.5 * ((bpm / TYPICAL_BPM).log2() / 0.8).powi(2)).exp()
}

fn rough_tempo(centered: &[f64]) -> f64 {
    let correlation = autocorrelation(centered, (FRAME_RATE * 8.0) as usize);
    let at = |seconds: f64| stats::lerp_at(&correlation, seconds * FRAME_RATE);
    let tempos = stats::steps(MIN_BPM, MAX_BPM, 0.25);
    let scores: Vec<f64> = tempos
        .iter()
        .map(|bpm| {
            let beat = 60.0 / bpm;
            (at(beat) + 0.5 * at(2.0 * beat) + at(4.0 * beat) + 0.5 * at(beat / 2.0)) * preference(*bpm)
        })
        .collect();
    tempos[stats::argmax(&scores)]
}

fn autocorrelation(signal: &[f64], lags: usize) -> Vec<f64> {
    let size = 2 * signal.len();
    let mut planner = RealFftPlanner::<f64>::new();
    let (forward, inverse) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let mut time = forward.make_input_vec();
    time[..signal.len()].copy_from_slice(signal);
    let mut spectrum = forward.make_output_vec();
    forward.process(&mut time, &mut spectrum).expect("buffers come from the same plan");
    for value in &mut spectrum {
        *value = Complex::new(value.norm_sqr(), 0.0);
    }
    inverse.process(&mut spectrum, &mut time).expect("the spectrum of a real signal is valid");
    time.truncate(lags);
    let zero_lag = time[0];
    time.iter().map(|v| v / zero_lag).collect()
}

/// Searches 3% around `rough` for the tempo whose beats, half beats and quarter beats stay in phase
/// with the onsets over the whole song. Returns its score and value.
fn refine(centered: &[f64], rough: f64) -> (f64, f64) {
    let tempos = stats::steps(rough * 0.97, rough * 1.03, 0.02);
    let scores: Vec<f64> = tempos
        .iter()
        .map(|bpm| [1.0, 2.0, 4.0].iter().map(|division| phase_lock(centered, bpm * division)).sum())
        .collect();
    let best = stats::argmax(&scores);
    (scores[best] * preference(rough), tempos[best])
}

/// Length of the average onset vector when time is wrapped around a circle once per beat.
fn phase_lock(centered: &[f64], bpm: f64) -> f64 {
    let step = Complex::from_polar(1.0, -std::f64::consts::TAU * bpm / 60.0 / FRAME_RATE);
    let mut turn = Complex::new(1.0, 0.0);
    let mut sum = Complex::new(0.0, 0.0);
    for value in centered {
        sum += turn * value;
        turn *= step;
    }
    sum.norm() / centered.len() as f64
}
