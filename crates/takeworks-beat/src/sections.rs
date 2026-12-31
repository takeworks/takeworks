//! Splits the song into quiet and loud parts by how much bass there is.

use crate::{
    onset::FRAME_RATE,
    stats,
    types::{Section, SectionKind},
};

/// Bass loudness that can be averaged over any stretch in constant time.
pub(crate) struct Loudness {
    sums: Vec<f64>,
}

impl Loudness {
    pub(crate) fn new(level: &[f64]) -> Self {
        let mut sums = vec![0.0];
        for value in level {
            sums.push(sums[sums.len() - 1] + value);
        }
        Self { sums }
    }

    /// Average between two times, in seconds.
    pub(crate) fn mean(&self, start: f64, end: f64) -> f64 {
        let last = self.sums.len() - 1;
        let from = ((start * FRAME_RATE) as usize).min(last - 1);
        let to = ((end * FRAME_RATE) as usize).clamp(from + 1, last);
        (self.sums[to] - self.sums[from]) / (to - from) as f64
    }
}

/// Labels the stretches between `edges` and joins neighbours with the same label.
pub(crate) fn find(loudness: &Loudness, edges: &[f64]) -> Vec<Section> {
    let levels: Vec<f64> = edges.windows(2).map(|e| loudness.mean(e[0], e[1])).collect();
    let mut loud = split_in_two(&levels);
    // One odd bar is a fill, not a section.
    for i in 1..loud.len().saturating_sub(1) {
        if loud[i - 1] == loud[i + 1] {
            loud[i] = loud[i - 1];
        }
    }

    let mut sections: Vec<Section> = Vec::new();
    for (edge, is_loud) in edges.windows(2).zip(loud) {
        let kind = if is_loud { SectionKind::Loud } else { SectionKind::Quiet };
        match sections.last_mut() {
            Some(previous) if previous.kind == kind => previous.end = edge[1],
            _ => sections.push(Section { start: edge[0], end: edge[1], kind }),
        }
    }
    sections
}

/// Two-group clustering. Everything counts as loud when the groups are too close to tell apart.
fn split_in_two(levels: &[f64]) -> Vec<bool> {
    let (mut low, mut high) = (stats::percentile(levels, 10.0), stats::percentile(levels, 85.0));
    for _ in 0..20 {
        let middle = (low + high) / 2.0;
        let (above, below): (Vec<f64>, Vec<f64>) = levels.iter().partition(|v| **v > middle);
        if !below.is_empty() {
            low = stats::mean(&below);
        }
        if !above.is_empty() {
            high = stats::mean(&above);
        }
    }
    let distinct = high - low > 0.08 * high;
    levels.iter().map(|v| !distinct || *v > (low + high) / 2.0).collect()
}
