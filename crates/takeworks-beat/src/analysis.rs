//! Runs every step in order.

use std::path::Path;

use crate::{
    Accent, BeatMap, Clip, Error, Section, SectionKind, accents, bars,
    decode::{SAMPLE_RATE, decode},
    grid::Grid,
    onset::Onsets,
    sections::{self, Loudness},
    stats, tempo,
};

const MIN_SECONDS: f64 = 8.0;

/// The analysis window reacts this long before a hit lands. Measured on songs with known beats.
const LATENCY: f64 = 0.014;

/// Analyzes a song file. Needs the `ffmpeg` program.
pub fn analyze_file(path: &Path, clip: Clip) -> Result<BeatMap, Error> {
    let mut map = analyze_samples(&decode(path, clip)?)?;
    map.shift(clip.start);
    Ok(map)
}

/// Analyzes mono samples at [`SAMPLE_RATE`]. Times are measured from the first sample.
pub fn analyze_samples(samples: &[f32]) -> Result<BeatMap, Error> {
    let duration = samples.len() as f64 / f64::from(SAMPLE_RATE);
    if duration < MIN_SECONDS {
        return Err(Error::TooShort { min: MIN_SECONDS, got: duration });
    }
    let onsets = Onsets::measure(samples);
    if onsets.all.iter().all(|s| *s == 0.0) {
        return Err(Error::Silent);
    }

    let grid = Grid::fit(&onsets, tempo::estimate(&onsets.all), duration);
    let loudness = Loudness::new(&onsets.bass_level);
    let mut beats = grid.beats(duration);
    let bar = bars::find(&onsets, &loudness, &beats, grid.period, duration);
    let mut bars: Vec<f64> = beats.iter().skip(bar.first).step_by(bars::BEATS_PER_BAR).copied().collect();
    if !grid.steady {
        beats.clear();
        bars.clear();
    }

    let marks = if grid.steady { bars.clone() } else { stats::steps(0.0, duration, 2.0) };
    let mut edges = vec![0.0];
    edges.extend(marks.into_iter().filter(|t| *t > 0.5));
    edges.push(duration);
    let sections = sections::find(&loudness, &edges);
    let drops = sections.iter().skip(1).filter(|s| s.kind == SectionKind::Loud).map(|s| s.start).collect();

    let late = |t: &f64| t + LATENCY;
    Ok(BeatMap {
        bpm: 60.0 / grid.period,
        steady: grid.steady,
        confidence: grid.confidence,
        phase_confidence: grid.phase_confidence,
        bar_confidence: if grid.steady { bar.confidence } else { 0.0 },
        beats: beats.iter().map(late).collect(),
        bars: bars.iter().map(late).collect(),
        accents: accents::find(&onsets, &grid).iter().map(|a| Accent { time: late(&a.time), ..*a }).collect(),
        sections,
        drops,
    })
}

impl BeatMap {
    fn shift(&mut self, seconds: f64) {
        let times = self.beats.iter_mut().chain(&mut self.bars).chain(&mut self.drops);
        times.for_each(|t| *t += seconds);
        self.accents.iter_mut().for_each(|a| a.time += seconds);
        for Section { start, end, .. } in &mut self.sections {
            *start += seconds;
            *end += seconds;
        }
    }
}
