//! Turns samples into onset strength: how suddenly the sound gets louder, frame by frame.

use realfft::RealFftPlanner;

use crate::{decode::SAMPLE_RATE, stats};

const WINDOW: usize = 1024;
const HOP: usize = 110;

/// Analysis frames per second, about 5 ms each.
pub(crate) const FRAME_RATE: f64 = SAMPLE_RATE as f64 / HOP as f64;

const BASS_BELOW_HZ: f64 = 150.0;
const TREBLE_HZ: (f64, f64) = (1500.0, 9000.0);

/// How far around a frame its background level is measured.
const BACKGROUND_SECONDS: f64 = 0.4;

/// Per-frame measurements that every later step reads.
pub(crate) struct Onsets {
    /// Onset strength of bass, treble and the full range added together.
    pub(crate) all: Vec<f64>,
    /// Onset strength of the bass alone.
    pub(crate) bass: Vec<f64>,
    /// `all` with bass counted twice. Used to place beats, which usually fall on the kick.
    pub(crate) weighted: Vec<f64>,
    /// Loudness of the bass on a log scale.
    pub(crate) bass_level: Vec<f64>,
}

impl Onsets {
    pub(crate) fn measure(samples: &[f32]) -> Self {
        let bin_hz = f64::from(SAMPLE_RATE) / WINDOW as f64;
        let is_bass = |bin: usize| (bin as f64 * bin_hz) < BASS_BELOW_HZ;
        let is_treble = |bin: usize| {
            let hz = bin as f64 * bin_hz;
            hz > TREBLE_HZ.0 && hz < TREBLE_HZ.1
        };

        let mut bass_level = Vec::new();
        // Rise of each band against two frames earlier, averaged over the band's bins.
        let mut rise = [const { Vec::new() }; 3];
        let mut history: [Vec<f32>; 2] = Default::default();
        for_each_spectrum(samples, |magnitudes| {
            let power: f64 =
                (0..magnitudes.len()).filter(|b| is_bass(*b)).map(|b| f64::from(magnitudes[b]).powi(2)).sum();
            bass_level.push(power.ln_1p());

            let level: Vec<f32> = magnitudes.iter().map(|m| (m * 10.0).ln_1p()).collect();
            if !history[0].is_empty() {
                let up = |b: usize| f64::from((level[b] - history[0][b]).max(0.0));
                rise[0].push(band_mean(level.len(), is_bass, up));
                rise[1].push(band_mean(level.len(), is_treble, up));
                rise[2].push(band_mean(level.len(), |_| true, up));
            }
            history.swap(0, 1);
            history[1] = level;
        });

        let [bass, treble, full] = rise.map(|r| normalize(&r));
        let all: Vec<f64> = (0..full.len()).map(|i| bass[i] + treble[i] + full[i]).collect();
        let weighted = all.iter().zip(&bass).map(|(a, b)| a + b).collect();
        Self { all, bass, weighted, bass_level }
    }
}

/// Strongest value within one frame of `time`, so a hit a few milliseconds off still counts.
pub(crate) fn peak_near(strength: &[f64], time: f64) -> f64 {
    let i = ((time * FRAME_RATE).round().max(1.0) as usize).min(strength.len() - 2);
    strength[i - 1].max(strength[i]).max(strength[i + 1])
}

fn for_each_spectrum(samples: &[f32], mut visit: impl FnMut(&[f32])) {
    let fft = RealFftPlanner::<f32>::new().plan_fft_forward(WINDOW);
    let (mut input, mut output) = (fft.make_input_vec(), fft.make_output_vec());
    let mut scratch = fft.make_scratch_vec();
    let mut magnitudes = vec![0.0; output.len()];
    let window: Vec<f32> = (0..WINDOW)
        .map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / (WINDOW - 1) as f64).cos()) as f32)
        .collect();

    let mut padded = vec![0.0; WINDOW / 2];
    padded.extend_from_slice(samples);
    padded.resize(samples.len() + WINDOW, 0.0);
    for frame in padded.windows(WINDOW).step_by(HOP) {
        for ((slot, sample), weight) in input.iter_mut().zip(frame).zip(&window) {
            *slot = sample * weight;
        }
        fft.process_with_scratch(&mut input, &mut output, &mut scratch).expect("buffers come from the same plan");
        for (magnitude, value) in magnitudes.iter_mut().zip(&output) {
            *magnitude = value.norm();
        }
        visit(&magnitudes);
    }
}

fn band_mean(bins: usize, in_band: impl Fn(usize) -> bool, value: impl Fn(usize) -> f64) -> f64 {
    let (sum, count) = (0..bins).filter(|b| in_band(*b)).fold((0.0, 0), |(s, n), b| (s + value(b), n + 1));
    sum / f64::from(count.max(1))
}

/// Subtracts the local background and scales to unit deviation, so bands can be added.
fn normalize(rise: &[f64]) -> Vec<f64> {
    let mut padded = vec![0.0];
    padded.extend_from_slice(rise);
    padded.push(0.0);

    let half = (FRAME_RATE * BACKGROUND_SECONDS) as usize / 2;
    let width = (2 * half + 1) as f64;
    let mut sums = vec![0.0];
    for value in &padded {
        sums.push(sums[sums.len() - 1] + value);
    }
    let above: Vec<f64> = (0..padded.len())
        .map(|i| {
            let background = (sums[(i + half + 1).min(padded.len())] - sums[i.saturating_sub(half)]) / width;
            (padded[i] - background).max(0.0)
        })
        .collect();
    let scale = stats::std_dev(&above) + 1e-9;
    above.iter().map(|v| v / scale).collect()
}
