//! Picks the strong hits.

use crate::{
    grid::Grid,
    onset::{FRAME_RATE, Onsets},
    stats,
    types::Accent,
};

/// Hits closer together than this count as one.
const MIN_GAP: f64 = 0.12;

/// Hits this close to a quarter beat are moved onto it.
const SNAP_WITHIN: f64 = 0.03;

const MIN_STRENGTH: f64 = 0.35;

pub(crate) fn find(onsets: &Onsets, grid: &Grid) -> Vec<Accent> {
    let strength = &onsets.all;
    let reach = (FRAME_RATE * MIN_GAP) as usize;
    let floor = stats::percentile(strength, 90.0);
    let peaks: Vec<usize> = (0..strength.len())
        .filter(|&i| {
            let around = &strength[i.saturating_sub(reach)..(i + reach + 1).min(strength.len())];
            strength[i] > floor && around.iter().all(|other| *other <= strength[i])
        })
        .collect();
    let full = stats::percentile(&peaks.iter().map(|i| strength[*i]).collect::<Vec<_>>(), 95.0);
    peaks
        .into_iter()
        .map(|i| {
            let time = i as f64 / FRAME_RATE;
            let line = grid.snap(time);
            let snapped = grid.steady && (line - time).abs() < SNAP_WITHIN;
            Accent { time: if snapped { line } else { time }, strength: (strength[i] / full).min(1.0) }
        })
        .filter(|accent| accent.strength > MIN_STRENGTH)
        .collect()
}
