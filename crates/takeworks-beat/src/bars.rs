//! Works out which beat starts each four-beat bar.

use crate::{
    onset::{Onsets, peak_near},
    sections::Loudness,
    stats,
};

pub(crate) const BEATS_PER_BAR: usize = 4;

pub(crate) struct BarStart {
    /// Index of the first beat that starts a bar.
    pub(crate) first: usize,
    pub(crate) confidence: f64,
}

/// Songs usually change at the start of a bar, so big jumps in bass vote first. The kick breaks ties.
pub(crate) fn find(onsets: &Onsets, loudness: &Loudness, beats: &[f64], period: f64, duration: f64) -> BarStart {
    let bar = BEATS_PER_BAR as f64 * period;
    let deviation = stats::std_dev(&onsets.bass_level) + 1e-9;
    let jumps: Vec<f64> = beats
        .iter()
        .map(|&t| {
            let inside = t > bar && t < duration - bar;
            if inside { (loudness.mean(t, t + bar) - loudness.mean(t - bar, t)).abs() / deviation } else { 0.0 }
        })
        .collect();

    let mut votes = [0.0; BEATS_PER_BAR];
    let mut changes = 0;
    for i in BEATS_PER_BAR..jumps.len().saturating_sub(BEATS_PER_BAR) {
        let around = &jumps[i - BEATS_PER_BAR..=i + BEATS_PER_BAR];
        if jumps[i] > 1.0 && around.iter().all(|other| *other <= jumps[i]) {
            votes[i % BEATS_PER_BAR] += jumps[i].powi(2);
            changes += 1;
        }
    }
    let kicks: [f64; BEATS_PER_BAR] = std::array::from_fn(|first| {
        let every_bar = beats.iter().skip(first).step_by(BEATS_PER_BAR);
        stats::mean(&every_bar.map(|t| peak_near(&onsets.bass, *t)).collect::<Vec<_>>())
    });

    let share = |values: &[f64], i: usize| values[i] / (values.iter().copied().fold(0.0, f64::max) + 1e-9);
    let trust_in_changes = (f64::from(changes) / 2.0).min(1.0);
    let scores: [f64; BEATS_PER_BAR] =
        std::array::from_fn(|i| share(&votes, i) * trust_in_changes + 0.6 * share(&kicks, i));
    let first = stats::argmax(&scores);
    let runner_up = (0..BEATS_PER_BAR).filter(|i| *i != first).map(|i| scores[i]).fold(0.0, f64::max);
    BarStart { first, confidence: (scores[first] - runner_up) / (scores[first] + 1e-9) }
}
