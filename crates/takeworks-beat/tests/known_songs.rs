//! Analyzes generated songs whose beats are known exactly.

use std::f64::consts::TAU;

use takeworks_beat::{BeatMap, Error, SAMPLE_RATE, SectionKind, analyze_samples};

const RATE: f64 = SAMPLE_RATE as f64;

/// Drum loop with a kick on every beat, a snare on beats two and four, and hats on half beats.
/// Kick, snare and bass drop out during `quiet` beats.
fn song(beats: &[f64], quiet: std::ops::Range<usize>) -> Vec<f32> {
    let mut out = vec![0.0f32; ((beats[beats.len() - 1] + 2.0) * RATE) as usize];
    let mut seed = 1u32;
    let mut noise = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        f64::from(seed) / f64::from(u32::MAX) * 2.0 - 1.0
    };
    let mut add = |at: f64, sound: &mut dyn FnMut(f64) -> f64| {
        let first = (at * RATE) as usize;
        for (i, slot) in out[first..].iter_mut().take((0.3 * RATE) as usize).enumerate() {
            *slot += (sound(i as f64 / RATE) * 0.3) as f32;
        }
    };
    for (i, pair) in beats.windows(2).enumerate() {
        for at in [pair[0], (pair[0] + pair[1]) / 2.0] {
            add(at, &mut |t| noise() * (-t / 0.015).exp() * 0.3);
        }
        if quiet.contains(&i) {
            continue;
        }
        add(pair[0], &mut |t| (TAU * (50.0 * t + 4.0 * (1.0 - (-t / 0.03).exp()))).sin() * (-t / 0.1).exp());
        add(pair[0], &mut |t| (TAU * 55.0 * t).sin() * (-t / 0.25).exp() * 0.5);
        if i % 2 == 1 {
            add(pair[0], &mut |t| noise() * (-t / 0.06).exp() * 0.5);
        }
    }
    out
}

fn even_beats(bpm: f64, first: f64, count: usize) -> Vec<f64> {
    (0..=count).map(|i| first + i as f64 * 60.0 / bpm).collect()
}

fn worst_error(map: &BeatMap, truth: &[f64]) -> f64 {
    let inside = map.beats.iter().filter(|b| **b >= truth[0] && **b <= truth[truth.len() - 1]);
    inside.map(|b| truth.iter().map(|t| (t - b).abs()).fold(f64::MAX, f64::min)).fold(0.0, f64::max)
}

#[test]
fn beats_land_within_ten_milliseconds() {
    for (bpm, first) in [(90.0, 0.31), (102.45, 0.74), (124.0, 0.1), (140.7, 1.2)] {
        let truth = even_beats(bpm, first, 96);
        let map = analyze_samples(&song(&truth, 0..0)).unwrap();
        assert!(map.steady, "{bpm} should be steady");
        assert!((map.bpm - bpm).abs() < 0.05, "expected {bpm}, got {}", map.bpm);
        assert!(map.beats.len() >= 96, "{bpm}: only {} beats", map.beats.len());
        assert!(worst_error(&map, &truth) < 0.010, "{bpm}: off by {}", worst_error(&map, &truth));
    }
}

#[test]
fn drop_is_found_after_a_breakdown() {
    let truth = even_beats(124.0, 0.1, 128);
    let map = analyze_samples(&song(&truth, 32..64)).unwrap();
    assert_eq!(map.drops.len(), 1, "{:?}", map.sections);
    assert!((map.drops[0] - truth[64]).abs() < 0.05, "drop at {}", map.drops[0]);
    assert!(map.sections.iter().any(|s| s.kind == SectionKind::Quiet && (s.start - truth[32]).abs() < 0.05));
    assert!(map.bars.iter().any(|b| (b - truth[64]).abs() < 0.010));
}

#[test]
fn changing_tempo_is_reported_as_unsteady() {
    let mut truth = vec![0.2];
    for i in 0..110 {
        truth.push(truth[i] + 60.0 / (95.0 + i as f64 * 0.32));
    }
    let map = analyze_samples(&song(&truth, 0..0)).unwrap();
    assert!(!map.steady);
    assert!(map.beats.is_empty() && map.bars.is_empty());
    assert!(!map.accents.is_empty(), "accents still work without a grid");
}

#[test]
fn unusable_audio_is_an_error() {
    assert!(matches!(analyze_samples(&[]), Err(Error::TooShort { .. })));
    assert!(matches!(analyze_samples(&vec![0.0; RATE as usize * 10]), Err(Error::Silent)));
}
