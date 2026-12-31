//! Checks the time of every word against the finished voice.

use takeworks_video::Sentence;

use crate::{Loudness, pieces::end_before_the_next, round, word::spoken};

/// A pause between words, in steps of 10 ms.
const PAUSE: usize = 25;
/// A word that was moved may land in the next pause, so the check is repeated.
const ROUNDS: usize = 5;

/// A word: when it starts, and how many letters it has, with the gap after it.
struct Timed {
    start: f64,
    letters: f64,
}

/// Listening often times the words after a pause too early, sometimes several at the same moment. Words that start in
/// silence move to where the voice starts, and share the time up to the next word whose time is believable. Returns
/// whether a word moved.
pub fn fit_words(sentences: &mut [Sentence], voice: &Loudness, duration: f64) -> bool {
    let mut has_moved = false;
    for _ in 0..ROUNDS {
        if !fit_once(sentences, voice, duration) {
            break;
        }
        has_moved = true;
    }
    has_moved
}

fn fit_once(sentences: &mut [Sentence], voice: &Loudness, duration: f64) -> bool {
    if sentences.is_empty() {
        return false;
    }
    let pauses: Vec<(f64, f64)> =
        voice.pauses(PAUSE).into_iter().map(|(a, b)| (a as f64 / 100.0, b as f64 / 100.0)).collect();
    let mut words: Vec<Timed> = sentences
        .iter()
        .flat_map(|sentence| {
            let letters = spoken(&sentence.text).into_iter().map(|word| word.chars().count() as f64 + 1.0);
            letters.zip(&sentence.words).map(|(letters, &start)| Timed { start, letters }).collect::<Vec<_>>()
        })
        .collect();
    let before: Vec<f64> = words.iter().map(|word| word.start).collect();
    let letters = |words: &[Timed]| words.iter().map(|word| word.letters).sum::<f64>();
    let silence: f64 = pauses.iter().map(|(a, b)| b - a).sum();
    // seconds this person needs for a letter
    let pace = (duration - silence) / letters(&words).max(1.0);

    let ends_silent = pauses.last().is_some_and(|(_, end)| *end >= voice.0.len() as f64 / 100.0 - 0.05);
    for q in 0..pauses.len() - usize::from(ends_silent) {
        let (silent, loud) = pauses[q];
        let end = |j: usize| words.get(j + 1).map_or(duration, |next| next.start);
        let is_early = |(j, word): &(usize, &Timed)| {
            // a word that starts as the voice fades still belongs to the part before
            let fades = silent > 0.0 && word.start < silent + 0.15 && end(*j) < loud - 0.2;
            silent - 0.1 <= word.start && word.start < loud - 0.08 && !fades
        };
        let early: Vec<usize> = words.iter().enumerate().filter(is_early).map(|(j, _)| j).collect();
        let (Some(&first), Some(&last)) = (early.first(), early.last()) else { continue };
        let stop = pauses.get(q + 1).map_or(duration, |next| next.0);
        let mut free = last + 1;
        // too little time to say all that: this one is early as well
        while words.get(free).is_some_and(|word| {
            word.start < stop - 0.05 && word.start - loud < letters(&words[first..free]) * pace * 0.6
        }) {
            free += 1;
        }
        let until = words.get(free).map_or(stop, |word| word.start.min(stop));
        let (all, mut said) = (letters(&words[first..free]), 0.0);
        for word in &mut words[first..free] {
            word.start = loud + (until - loud) * said / all;
            said += word.letters;
        }
    }
    for i in 1..words.len() {
        words[i].start = words[i].start.max(words[i - 1].start + 0.06);
    }
    let after: Vec<f64> = words.iter().map(|word| round(word.start, 2)).collect();
    if !after.iter().zip(&before).any(|(after, before)| (after - before).abs() >= 0.03) {
        return false;
    }
    let mut times = after.into_iter();
    for sentence in &mut *sentences {
        sentence.words = times.by_ref().take(sentence.words.len()).collect();
        if let (Some(&first), Some(&last)) = (sentence.words.first(), sentence.words.last()) {
            sentence.start = first;
            sentence.end = round(sentence.end.max(last + 0.1), 2);
        }
    }
    end_before_the_next(sentences);
    true
}
