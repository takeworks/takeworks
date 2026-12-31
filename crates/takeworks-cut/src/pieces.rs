//! Cuts the kept sentences out of the footage and joins them.

use serde::{Deserialize, Serialize};
use takeworks_video::Sentence;

use crate::{FPS, Kept, Loudness, RATE, Word, matching, round, word::spoken};

/// Samples of one picture, on each side.
const FRAME: usize = RATE / FPS;
/// Samples over which a piece fades in and out, so that a join makes no click.
const FADE: usize = 480;
/// Half a second of silence at the end, in pictures.
const TAIL: usize = FPS / 2;

/// A part of the original that was downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Part {
    /// Its first second in the original.
    #[serde(rename = "a")]
    pub start: f64,
    /// Its last second.
    #[serde(rename = "b")]
    pub end: f64,
    /// The second of the original at which the downloaded file starts.
    #[serde(default)]
    pub offset: f64,
}

/// A stretch of footage in the new video, in pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    /// Number of the part it comes from.
    #[serde(rename = "region")]
    pub part: usize,
    /// Its first picture in that part.
    #[serde(rename = "k")]
    pub from: usize,
    /// How many pictures it has.
    #[serde(rename = "n")]
    pub count: usize,
    /// Its first picture in the new video.
    #[serde(rename = "g")]
    pub at: usize,
}

/// The new video.
#[derive(Debug, Clone, PartialEq)]
pub struct Cut {
    /// Where its pictures come from.
    pub pieces: Vec<Piece>,
    /// Its sound: both sides in turn.
    pub samples: Vec<i16>,
    /// Seconds.
    pub duration: f64,
    /// What is said, and when.
    pub sentences: Vec<Sentence>,
    /// When each line on the board is said.
    pub board: Vec<f64>,
}

/// The footage and what is said in it.
#[derive(Debug, Clone, Copy)]
pub struct Footage<'a> {
    /// The downloaded parts.
    pub parts: &'a [Part],
    /// The sound of each part: both sides in turn.
    pub sounds: &'a [Vec<i16>],
    /// Every word.
    pub words: &'a [Word],
}

/// Joins the sentences. [`fit_words`](crate::fit_words) then checks their times against the finished sound.
/// `board` has the numbers of the words at which a line appears on the board. `None` when nothing
/// is left.
pub fn cut(footage: Footage, kept: &[Kept], board: &[usize]) -> Option<Cut> {
    let Footage { parts, sounds, words } = footage;
    if kept.iter().any(|s| s.until >= words.len() || s.started > s.until || words[s.started].3 >= parts.len()) {
        return None;
    }
    let loudness: Vec<Loudness> = sounds.iter().map(|sound| Loudness::of(sound, 2)).collect();
    let spans = without_skipped(spans(parts, &loudness, words, kept), parts, words, kept);
    if spans.is_empty() {
        return None;
    }
    let (mut pieces, mut samples, mut at) = (Vec::new(), Vec::new(), 0);
    for span in spans {
        let from = (span.start * FPS as f64).round_ties_even() as usize;
        let count = (((span.end - span.start) * FPS as f64).round_ties_even() as usize).max(3);
        add_faded(&mut samples, &sounds[span.part], from * FRAME, count * FRAME);
        pieces.push(Piece { part: span.part, from, count, at });
        at += count;
    }
    samples.resize(samples.len() + TAIL * FRAME * 2, 0);
    let duration = round((at + TAIL) as f64 / FPS as f64, 3);

    let place = |part: usize, second: f64| new_second(&pieces, part, second);
    let mut sentences: Vec<Sentence> = kept
        .iter()
        .map(|sentence| {
            let heard = &words[sentence.started..=sentence.until];
            let (part, offset) = (heard[0].3, parts[heard[0].3].start);
            let (start, end) = (heard[0].1 - offset, heard[heard.len() - 1].2 - offset);
            let names: Vec<(String, f64)> = heard.iter().map(|word| (word.plain(), word.1 - offset)).collect();
            let times = matching::times(&spoken(&sentence.wording), &names, (start, end));
            Sentence {
                text: sentence.wording.clone(),
                start: round(place(part, start), 2),
                end: round(place(part, end), 2),
                words: times.into_iter().map(|time| round(place(part, time), 2)).collect(),
                ..Sentence::default()
            }
        })
        .collect();
    end_before_the_next(&mut sentences);
    let board = board.iter().filter_map(|&word| words.get(word));
    let board = board.map(|word| round(place(word.3, word.1 - parts[word.3].start), 2)).collect();
    Some(Cut { pieces, samples, duration, sentences, board })
}

pub(crate) fn end_before_the_next(sentences: &mut [Sentence]) {
    for i in 1..sentences.len() {
        sentences[i - 1].end = sentences[i - 1].end.min(sentences[i].start);
    }
}

/// A stretch of one part, in seconds of that part.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    part: usize,
    start: f64,
    end: f64,
}

/// Where to cut around every sentence: in the quietest moment near its first and its last word.
fn spans(parts: &[Part], loudness: &[Loudness], words: &[Word], kept: &[Kept]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for (k, sentence) in kept.iter().enumerate() {
        let part = words[sentence.started].3;
        let offset = parts[part].start;
        let near = |i: Option<usize>| i.and_then(|i| words.get(i)).filter(|word| word.3 == part);
        let (first, last) = (words[sentence.started].1 - offset, words[sentence.until].2 - offset);
        let before = near(sentence.started.checked_sub(1))
            .map_or(0.3, |word| (first - (word.1 - offset) - 0.12).clamp(0.04, 0.3));
        let after =
            near(Some(sentence.until + 1)).map_or(0.35, |word| (word.1 - offset - last + 0.04).clamp(0.05, 0.35));
        let start = loudness[part].quietest(first, before, 0.03);
        let end = loudness[part].quietest(last, 0.06, after);
        let follows = k > 0 && sentence.started == kept[k - 1].until + 1;
        match spans.last_mut().filter(|span| span.part == part) {
            // said in one go: it stays in one piece
            Some(span) if follows && start - span.end < 0.9 => span.end = end,
            span => {
                let free = span.map_or(0.0, |span| span.end);
                spans.push(Span { part, start: start.max(free), end });
            }
        }
    }
    spans
}

/// Takes out what the plan wants to skip.
fn without_skipped(mut spans: Vec<Span>, parts: &[Part], words: &[Word], kept: &[Kept]) -> Vec<Span> {
    for sentence in kept {
        let part = words[sentence.started].3;
        for skip in &sentence.skip {
            let [from, to] = skip.map(|second| second - parts[part].start);
            let split = |span: Span| {
                if span.part != part || to <= span.start || from >= span.end {
                    return vec![span];
                }
                let halves = [Span { end: span.end.min(from), ..span }, Span { start: span.start.max(to), ..span }];
                halves.into_iter().filter(|half| half.end - half.start > 0.12).collect()
            };
            spans = spans.into_iter().flat_map(split).collect();
        }
    }
    spans
}

/// Copies `count` samples of each side. Past the end of the sound there is silence.
fn add_faded(target: &mut Vec<i16>, sound: &[i16], from: usize, count: usize) {
    let strength = |i: usize| (i.min(count - 1 - i) as f64 / (FADE - 1) as f64).min(1.0);
    for i in 0..count {
        for side in 0..2 {
            let sample = sound.get((from + i) * 2 + side).copied().unwrap_or(0);
            target.push((f64::from(sample) / 32768.0 * strength(i) * 32767.0) as i16);
        }
    }
}

/// Where a second of a part is in the new video.
fn new_second(pieces: &[Piece], part: usize, second: f64) -> f64 {
    let seconds = |pictures: usize| pictures as f64 / FPS as f64;
    let own = || pieces.iter().filter(|piece| piece.part == part);
    let holds = |p: &&Piece| (seconds(p.from) - 0.2..seconds(p.from + p.count) + 0.05).contains(&second);
    let distance = |piece: &Piece| (seconds(piece.from) - second).abs();
    let piece = own().find(holds).or_else(|| own().min_by(|a, b| distance(a).total_cmp(&distance(b))));
    piece.map_or(0.0, |piece| {
        let start = seconds(piece.at);
        (start + second - seconds(piece.from)).min(seconds(piece.at + piece.count)).max(start)
    })
}
