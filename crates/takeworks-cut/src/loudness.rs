//! How loud a sound is over time.

use crate::STEP;

/// A stretch of low sound shorter than this, in steps, is part of speaking.
const LOW: f64 = 0.12;

/// Loudness every 10 ms.
#[derive(Debug, Clone, PartialEq)]
pub struct Loudness(pub Vec<f64>);

impl Loudness {
    /// Measures a sound, slightly smoothed. `sound` has the samples of all channels in turn.
    pub fn of(sound: &[i16], channels: usize) -> Self {
        Self(smooth(&steps(sound, channels), 7))
    }

    /// The value that `share` percent of the steps stay below.
    pub(crate) fn percentile(&self, share: f64) -> f64 {
        percentile(&self.0, share)
    }

    /// Stretches of near silence that last at least `shortest` steps: the first step, and the one after the last.
    pub fn pauses(&self, shortest: usize) -> Vec<(usize, usize)> {
        let limit = self.percentile(80.0) * LOW;
        runs(self.0.iter().map(|&loud| loud < limit)).into_iter().filter(|(a, b)| b - a >= shortest).collect()
    }

    /// The quietest second from `before` seconds before `at` until `after` seconds after it.
    pub(crate) fn quietest(&self, at: f64, before: f64, after: f64) -> f64 {
        let from = ((at - before) * 100.0).max(0.0) as usize;
        let to = (((at + after) * 100.0).max(0.0) as usize).min(self.0.len());
        let near = (from..to).min_by(|&a, &b| self.0[a].total_cmp(&self.0[b]));
        near.map_or(at, |step| step as f64 / 100.0)
    }

    /// The mean from one step to another. Not a number when there is nothing between them.
    pub(crate) fn mean(&self, from: usize, to: usize) -> f64 {
        let part = self.0.get(from..to.min(self.0.len())).unwrap_or_default();
        part.iter().sum::<f64>() / part.len() as f64
    }
}

/// The strength of every step.
pub(crate) fn steps(sound: &[i16], channels: usize) -> Vec<f64> {
    let channels = channels.max(1);
    let level = |frame: &[i16]| frame.iter().map(|&s| f64::from(s)).sum::<f64>() / channels as f64 / 32768.0;
    let strength = |step: &[i16]| {
        let power = step.chunks_exact(channels).map(|frame| level(frame).powi(2)).sum::<f64>();
        (power / STEP as f64).sqrt()
    };
    sound.chunks_exact(STEP * channels).map(strength).collect()
}

/// The mean of each value and its neighbours, `width` values in all. Outside there is silence.
pub(crate) fn smooth(values: &[f64], width: usize) -> Vec<f64> {
    let side = width / 2;
    let around = |i: usize| &values[i.saturating_sub(side)..(i + side + 1).min(values.len())];
    (0..values.len()).map(|i| around(i).iter().sum::<f64>() / width as f64).collect()
}

pub(crate) fn percentile(values: &[f64], share: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let Some(last) = sorted.len().checked_sub(1) else { return 0.0 };
    let place = share / 100.0 * last as f64;
    let (low, high) = (sorted[place as usize], sorted[(place as usize + 1).min(last)]);
    low + (high - low) * place.fract()
}

/// Where a condition holds without a break: the first index, and the one after the last.
pub(crate) fn runs(holds: impl IntoIterator<Item = bool>) -> Vec<(usize, usize)> {
    let (mut all, mut start, mut end) = (Vec::new(), None, 0);
    for (i, holds) in holds.into_iter().enumerate() {
        match (holds, start) {
            (true, None) => start = Some(i),
            (false, Some(from)) => {
                all.push((from, i));
                start = None;
            }
            _ => {}
        }
        end = i + 1;
    }
    all.extend(start.map(|from| (from, end)));
    all
}
