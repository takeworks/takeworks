//! Fits an even beat grid to the onsets and checks whether the song really follows it.

use crate::{
    onset::{Onsets, peak_near},
    stats,
};

const WINDOW_SECONDS: f64 = 8.0;
const WINDOW_STEP: f64 = 4.0;

/// Drift smaller than this is measurement noise.
const IGNORED_DRIFT: f64 = 0.008;

/// An even grid, plus the small drift measured along the song.
pub(crate) struct Grid {
    /// Seconds between beats.
    pub(crate) period: f64,
    /// Whether the song keeps to the grid.
    pub(crate) steady: bool,
    pub(crate) confidence: f64,
    pub(crate) phase_confidence: f64,
    offset: f64,
    drift: Drift,
}

/// How far the hits sit from the grid in each window along the song.
struct Drift {
    centers: Vec<f64>,
    shifts: Vec<f64>,
    /// How clearly each window prefers its shift.
    clarity: Vec<f64>,
}

impl Grid {
    pub(crate) fn fit(onsets: &Onsets, bpm: f64, duration: f64) -> Self {
        let mut period = 60.0 / bpm;
        let mut offset = best_offset(onsets, period, duration);
        for _ in 0..3 {
            let drift = Drift::measure(onsets, period, offset, duration);
            let Some((slope, shift)) = drift.trend(duration) else { break };
            period *= 1.0 + slope;
            offset = (offset + shift).rem_euclid(period);
        }

        let mut drift = Drift::measure(onsets, period, offset, duration);
        let clarity = stats::median(&drift.clarity);
        let on_grid = drift.share_on_grid();
        let steady = on_grid >= 0.8 && clarity > 0.5;
        drift.smooth();

        let on_beat = strength_on_grid(&onsets.weighted, period, offset, 0.0, duration);
        let off_beat = strength_on_grid(&onsets.weighted, period, offset + period / 2.0, 0.0, duration);
        Self {
            period,
            steady,
            confidence: (on_grid * (clarity / 1.5).min(1.0)).clamp(0.0, 1.0),
            phase_confidence: ((1.0 - off_beat / (on_beat + 1e-9)) * 2.5).clamp(0.0, 1.0),
            offset,
            drift,
        }
    }

    /// Every beat inside the song.
    pub(crate) fn beats(&self, duration: f64) -> Vec<f64> {
        let count = ((duration - self.offset) / self.period) as usize + 1;
        (0..count)
            .map(|n| self.follow_drift(self.offset + n as f64 * self.period))
            .filter(|t| (0.0..duration).contains(t))
            .collect()
    }

    /// The quarter-beat position closest to `time`.
    pub(crate) fn snap(&self, time: f64) -> f64 {
        let quarter = self.period / 4.0;
        self.follow_drift(self.offset + ((time - self.offset) / quarter).round() * quarter)
    }

    fn follow_drift(&self, time: f64) -> f64 {
        if self.steady { time + self.drift.at(time) } else { time }
    }
}

impl Drift {
    fn measure(onsets: &Onsets, period: f64, offset: f64, duration: f64) -> Self {
        let shifts = stats::steps(-period / 4.0, period / 4.0, 0.005);
        let deviation = stats::std_dev(&onsets.weighted) + 1e-9;
        let mut drift = Self { centers: Vec::new(), shifts: Vec::new(), clarity: Vec::new() };
        for start in stats::steps(0.0, duration - WINDOW_SECONDS + 1.0, WINDOW_STEP) {
            let end = start + WINDOW_SECONDS;
            let scores: Vec<f64> = shifts
                .iter()
                .map(|shift| strength_on_grid(&onsets.weighted, period / 2.0, offset + shift, start, end))
                .collect();
            let best = stats::argmax(&scores);
            drift.centers.push(start + WINDOW_SECONDS / 2.0);
            drift.shifts.push(shifts[best]);
            drift.clarity.push((scores[best] - stats::median(&scores)) / deviation);
        }
        drift
    }

    /// Straight line through the drift, ignoring outliers. `None` when too few windows agree.
    fn trend(&self, duration: f64) -> Option<(f64, f64)> {
        let middle = stats::median(&self.shifts);
        let (x, y): (Vec<f64>, Vec<f64>) = (0..self.shifts.len())
            .filter(|i| (self.shifts[*i] - middle).abs() < 0.04 && self.clarity[*i] > 0.3)
            .map(|i| (self.centers[i], self.shifts[i]))
            .unzip();
        if x.len() < 4 {
            None
        } else if duration > 25.0 {
            Some(stats::fit_line(&x, &y))
        } else {
            Some((0.0, stats::median(&y)))
        }
    }

    /// Share of windows that agree with the grid. Windows without clear drums do not count against it.
    fn share_on_grid(&self) -> f64 {
        let typical = stats::median(&self.clarity);
        let agrees = |i: &usize| {
            let unclear = self.clarity[*i] < 0.25 && self.clarity[*i] < typical / 2.0;
            self.shifts[*i].abs() < 0.025 || unclear
        };
        (0..self.shifts.len()).filter(agrees).count() as f64 / self.shifts.len().max(1) as f64
    }

    fn smooth(&mut self) {
        let last = self.shifts.len().saturating_sub(1);
        self.shifts = (0..self.shifts.len())
            .map(|i| stats::median(&[self.shifts[i.saturating_sub(1)], self.shifts[i], self.shifts[(i + 1).min(last)]]))
            .map(|shift| if shift.abs() < IGNORED_DRIFT { 0.0 } else { shift })
            .collect();
    }

    fn at(&self, time: f64) -> f64 {
        stats::lerp_at(&self.shifts, (time - self.centers[0]) / WINDOW_STEP)
    }
}

fn best_offset(onsets: &Onsets, period: f64, duration: f64) -> f64 {
    let offsets = stats::steps(0.0, period, 0.004);
    let scores: Vec<f64> = offsets
        .iter()
        .map(|o| [&onsets.weighted, &onsets.bass].iter().map(|s| strength_on_grid(s, period, *o, 0.0, duration)).sum())
        .collect();
    offsets[stats::argmax(&scores)]
}

/// Average onset strength at the grid lines between `start` and `end`.
fn strength_on_grid(strength: &[f64], period: f64, offset: f64, start: f64, end: f64) -> f64 {
    let first = offset + ((start - offset) / period).ceil() * period;
    let lines = stats::steps(first, end, period);
    stats::mean(&lines.iter().map(|t| peak_near(strength, *t)).collect::<Vec<_>>())
}
