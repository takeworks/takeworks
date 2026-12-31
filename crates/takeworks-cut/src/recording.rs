//! Takes the stumbles and the long silences out of a recording of the user's own voice.

use takeworks_video::Sentence;

use crate::{
    RATE, STEP, Word,
    loudness::{percentile, runs, smooth, steps},
    matching,
    pieces::end_before_the_next,
    round,
    word::spoken,
};

/// Silence before the first word, in seconds.
const HEAD: f64 = 0.12;
/// Samples over which a piece fades in and out.
const FADE: usize = 384;

/// The voice after cutting.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// Its sound, one channel.
    pub samples: Vec<i16>,
    /// Seconds.
    pub duration: f64,
    /// What is said, and when.
    pub sentences: Vec<Sentence>,
}

/// Keeps the passages of a recording and shortens the silences in and between them. A passage is the numbers of its
/// first and last word with its caption; `tail` is the silence at the end in seconds. `None` when nothing is left.
pub fn cut_recording(
    sound: &[i16],
    words: &[Word],
    passages: &[(usize, usize, String)],
    tail: f64,
) -> Option<Recording> {
    if passages.is_empty() || passages.iter().any(|(a, b, _)| a > b || *b >= words.len()) {
        return None;
    }
    let levels: Vec<f64> = steps(sound, 1).iter().map(|level| 20.0 * (level + 1e-6).log10()).collect();
    let levels = smooth(&levels, 5);
    let count = levels.len();
    let (quiet, loud) = (percentile(&levels, 8.0), percentile(&levels, 90.0));
    let limit = quiet + 0.38 * (loud - quiet);
    let silences: Vec<(usize, usize)> =
        runs(levels.iter().map(|level| *level <= limit)).into_iter().filter(|(a, b)| b - a > 12).collect();

    // the edge of a passage moves into the middle of the silence next to it
    let edge = |second: f64| {
        let step = second * 100.0;
        let distance = |(a, b): (usize, usize)| (a as f64 - step).max(step - b as f64).max(0.0);
        let near = silences.iter().copied().min_by(|a, b| distance(*a).total_cmp(&distance(*b)));
        near.filter(|silence| distance(*silence) < 35.0).map_or(step as usize, |(a, b)| usize::midpoint(a, b))
    };
    let edges: Vec<(usize, usize)> = passages
        .iter()
        .map(|&(a, b, _)| (if a > 0 { edge(words[a].1) } else { 0 }, words.get(b + 1).map_or(count, |w| edge(w.1))))
        .collect();
    let mut keeps = vec![false; count];
    for &(a, b) in &edges {
        keeps[a.min(count)..b.clamp(a.min(count), count)].fill(true);
    }
    for &(a, b) in &silences {
        let (is_first, is_last) = (!keeps[..a].contains(&true), !keeps[b..].contains(&true));
        let is_edge = edges.iter().any(|&(_, end)| end.abs_diff(usize::midpoint(a, b)) < 30);
        let rest = if is_edge { 18 } else { 11 };
        let from = a + if is_first { 0 } else { rest };
        let to = b - if is_last {
            0
        } else if is_first {
            8
        } else {
            rest
        };
        if from < to {
            keeps[from..to].fill(false);
        }
    }
    let kept: Vec<(usize, usize)> = runs(keeps).into_iter().filter(|(a, b)| b - a > 6).collect();
    if kept.is_empty() {
        return None;
    }

    let mut samples = vec![0; (HEAD * RATE as f64) as usize];
    // first and last second of a piece in the recording, and its first second in the new voice
    let (mut pieces, mut at) = (Vec::new(), HEAD);
    for &(a, b) in &kept {
        add_faded(&mut samples, &sound[a * STEP..b * STEP]);
        pieces.push((a as f64 / 100.0, b as f64 / 100.0, at));
        at += (b - a) as f64 / 100.0;
    }
    samples.resize(samples.len() + (tail.max(0.0) * RATE as f64) as usize, 0);

    let place = |second: f64| {
        for &(from, to, at) in &pieces {
            if second < from {
                return at;
            }
            if second < to {
                return at + second - from;
            }
        }
        pieces.last().map_or(0.0, |(from, to, at)| at + to - from)
    };
    // inside a silence nothing is said yet
    let heard = |second: f64| {
        let inside = |(a, b): &&(usize, usize)| (*a as f64..*b as f64).contains(&(second * 100.0));
        silences.iter().find(inside).map_or(second, |(_, b)| *b as f64 / 100.0)
    };
    let mut sentences: Vec<Sentence> = passages
        .iter()
        .zip(&edges)
        .map(|((a, b, text), &(from, to))| {
            let start = heard(words[*a].1.max(from as f64 / 100.0));
            let silence = silences.iter().find(|(x, y)| (*x..=*y).contains(&to));
            let end = (start + 0.1).max(silence.map_or(to, |(x, _)| *x) as f64 / 100.0);
            let names: Vec<(String, f64)> = words[*a..=*b].iter().map(|word| (word.plain(), word.1)).collect();
            let times = matching::times(&spoken(text), &names, (start, end));
            let mut times: Vec<f64> = times.into_iter().map(|time| place(heard(start.max(time)))).collect();
            for i in 1..times.len() {
                times[i] = times[i].max(times[i - 1] + 0.04);
            }
            Sentence {
                text: text.clone(),
                start: round(place(start), 2),
                end: round(place(end), 2),
                words: times.into_iter().map(|time| round(time, 2)).collect(),
                ..Sentence::default()
            }
        })
        .collect();
    end_before_the_next(&mut sentences);
    let duration = round(samples.len() as f64 / RATE as f64, 3);
    Some(Recording { samples, duration, sentences })
}

fn add_faded(target: &mut Vec<i16>, piece: &[i16]) {
    let strength = |i: usize| (i.min(piece.len() - 1 - i) as f64 / (FADE - 1) as f64).min(1.0);
    let sample = |(i, sample): (usize, &i16)| (f64::from(*sample) / 32768.0 * strength(i) * 32767.0) as i16;
    target.extend(piece.iter().enumerate().map(sample));
}
