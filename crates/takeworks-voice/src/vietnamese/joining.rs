//! Puts the parts of a reading together, and finds readings with words that are not in the text.

use super::{
    language::{is_only_cue, syllables},
    sentences::Gap,
};
use crate::Sound;

/// Samples in a second of this voice.
pub const RATE: u32 = 48_000;
const HUNDREDTH: usize = RATE as usize / 100;
/// Softer than this counts as silence (-45 dB).
const SILENCE: f32 = 0.005_623_413;
/// A burst of sound is louder than this share of the loudest moment (-18 dB).
const BURST: f32 = 0.125_892_54;
/// Only very short texts are checked, in longer ones syllables flow together.
const MOST_CHECKED: usize = 3;

/// The silent samples at both ends.
pub fn silent_ends(samples: &[f32]) -> (usize, usize) {
    let loud = |part: &[f32]| part.iter().map(|sample| sample.abs()).sum::<f32>() / HUNDREDTH as f32 > SILENCE;
    let parts = samples.as_chunks::<HUNDREDTH>().0;
    let first = parts.iter().position(|part| loud(part));
    let last = parts.iter().rposition(|part| loud(part));
    match first.zip(last) {
        Some((first, last)) => (first * HUNDREDTH, samples.len() - (last + 1) * HUNDREDTH),
        None => (samples.len(), 0),
    }
}

/// One sound of all parts. Silence is added only where the pause between two parts is too short.
pub fn join(parts: &[Vec<f32>], gaps: &[Gap]) -> Sound {
    let mut samples: Vec<f32> = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        if let Some((before, gap)) = at.checked_sub(1).and_then(|at| parts.get(at).zip(gaps.get(at))) {
            let (start, end) = silent_ends(before);
            let end = if start == before.len() { start } else { end };
            let wanted = (gap.seconds() * RATE as f32) as usize;
            samples.resize(samples.len() + wanted.saturating_sub(end + silent_ends(part).0), 0.0);
        }
        samples.extend_from_slice(part);
    }
    Sound { rate: RATE, samples }
}

/// How many separate bursts of sound there are, about one for each syllable.
pub fn bursts(samples: &[f32]) -> usize {
    let power =
        |part: &[f32; HUNDREDTH]| (part.iter().map(|sample| sample * sample).sum::<f32>() / HUNDREDTH as f32).sqrt();
    let loudness: Vec<f32> = samples.as_chunks::<HUNDREDTH>().0.iter().map(power).collect();
    let most = loudness.iter().copied().fold(0.0, f32::max);
    if most <= 1e-6 {
        return 0;
    }
    let mut bursts: Vec<(usize, usize)> = Vec::new();
    for at in (0..loudness.len()).filter(|at| loudness[*at] > most * BURST) {
        match bursts.last_mut() {
            // silence of 60 ms or less belongs to the burst
            Some((_, last)) if at - *last <= 6 => *last = at,
            _ => bursts.push((at, at)),
        }
    }
    bursts.iter().filter(|(first, last)| last - first + 1 >= 3).count()
}

/// How likely a reading holds more than its text. The smaller one of two is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Doubt {
    /// Read it again.
    pub suspicious: bool,
    bursts: usize,
    frames: usize,
}

impl Doubt {
    /// Checks a reading that took this many of the frames it was allowed.
    pub fn about(samples: &[f32], signs: &str, frames: usize, most: usize) -> Self {
        let full = frames + 1 >= most;
        if is_only_cue(signs) {
            return Self { suspicious: full, bursts: 0, frames };
        }
        let syllables = syllables(signs);
        if syllables == 0 || syllables > MOST_CHECKED || signs.contains("<|emotion_") {
            return Self { suspicious: false, bursts: 0, frames: 0 };
        }
        let bursts = bursts(samples);
        Self { suspicious: bursts > syllables || (syllables <= 2 && full), bursts, frames }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(seconds: f64) -> Vec<f32> {
        (0..(seconds * f64::from(RATE)) as usize).map(|at| (0.3 * (at as f64 * 0.05).sin()) as f32).collect()
    }

    fn quiet(seconds: f64) -> Vec<f32> {
        vec![0.0; (seconds * f64::from(RATE)) as usize]
    }

    #[test]
    fn sounds_are_measured_and_joined_as_in_python() {
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/vietnamese.json")).unwrap();
        let first = [quiet(0.1), tone(0.2), quiet(0.1), tone(0.15), quiet(0.2)].concat();
        let second = [quiet(0.05), tone(0.3), quiet(0.02)].concat();
        let sound = &expected["sound"];
        assert_eq!(serde_json::json!([bursts(&first), bursts(&second)]), sound["bursts"]);
        assert_eq!(serde_json::json!([silent_ends(&first), silent_ends(&second)]), sound["edges"]);
        let parts = [first, second];
        for (at, gap) in [Gap::Paragraph, Gap::Sentence, Gap::Pause].into_iter().enumerate() {
            assert_eq!(join(&parts, &[gap]).samples.len(), sound["joined"][at]);
        }
        assert_eq!(join(&[], &[]).samples.len(), 0);
    }

    #[test]
    fn a_short_text_with_too_many_bursts_is_doubted() {
        let twice = [tone(0.2), quiet(0.2), tone(0.2)].concat();
        assert!(Doubt::about(&twice, "tʃˈaːw", 5, 13).suspicious);
        assert!(!Doubt::about(&tone(0.2), "tʃˈaːw", 5, 13).suspicious);
        assert!(Doubt::about(&tone(0.2), "tʃˈaːw", 13, 13).suspicious);
    }
}
