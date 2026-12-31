//! Cuts a text into parts the model can read at once, at the ends of sentences where it can. Follows VieNeu-TTS (Apache-2.0).

use std::sync::LazyLock;

use fancy_regex::Regex;

/// The most letters in one part.
pub const LONGEST: usize = 256;
/// A part shorter than this joins its neighbour: alone, the model tends to say words that are not there.
const SHORTEST: usize = 20;
/// A part may be this much too long when only a few letters would be left over.
const SLACK: usize = 15;

/// Why two parts are apart. It decides how long the pause between them is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gap {
    /// A new line.
    Paragraph,
    /// The end of a sentence.
    Sentence,
    /// A pause inside a sentence.
    Pause,
}

impl Gap {
    /// The gap behind a part of a paragraph.
    pub fn after(part: &str) -> Self {
        if part.trim_end().ends_with(['.', '!', '?']) { Self::Sentence } else { Self::Pause }
    }

    /// The shortest pause, in seconds.
    pub fn seconds(self) -> f32 {
        match self {
            Self::Paragraph => 0.70,
            Self::Sentence => 0.50,
            Self::Pause => 0.30,
        }
    }
}

static SMALL_PAUSE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?<=[,;:\-–—])\s+").expect("a fixed pattern"));
static WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<en>.*?</en>|\S+").expect("a fixed pattern"));
static LAUGH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<\|emotion_\d+\|>").expect("a fixed pattern"));

/// The sentences of a text. A sentence does not end inside quotes or brackets.
pub fn sentences(text: &str) -> Vec<String> {
    match scan(text, true) {
        (sentences, true) => sentences,
        // a bracket is missing: ignore them all, or the rest would be one endless sentence
        _ => scan(text, false).0,
    }
}

fn scan(text: &str, with_quotes: bool) -> (Vec<String>, bool) {
    let letters: Vec<char> = text.chars().collect();
    let ends = |letter: &&char| ".!?…".contains(**letter);
    let closes = |letter: &&char| ")]}”’»›」』\"'".contains(**letter);
    let (mut found, mut start, mut at, mut depth, mut quoted) = (Vec::new(), 0, 0, 0usize, false);
    while let Some(letter) = letters.get(at) {
        match letter {
            '"' if with_quotes => quoted = !quoted,
            '(' | '[' | '{' | '“' | '‘' | '«' | '‹' | '「' | '『' if with_quotes => depth += 1,
            ')' | ']' | '}' | '”' | '’' | '»' | '›' | '」' | '』' if with_quotes => {
                depth = depth.saturating_sub(1)
            }
            _ if ends(&letter) && depth == 0 && !quoted => {
                let mut end = at + letters[at..].iter().take_while(ends).count();
                end += letters[end..].iter().take_while(closes).count();
                if letters.get(end).is_none_or(|next| next.is_whitespace()) {
                    found.push(letters[start..end].iter().collect::<String>());
                    start = end;
                }
                at = end;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    found.push(letters[start..].iter().collect());
    let found =
        found.iter().map(|sentence| sentence.trim().to_owned()).filter(|sentence| !sentence.is_empty()).collect();
    (found, depth == 0 && !quoted)
}

/// Fills parts with whole sentences. A sentence that is too long is cut at its commas, then between words.
pub fn parts(sentences: &[String], longest: usize) -> Vec<String> {
    let mut filling = Filling { done: Vec::new(), open: String::new(), longest };
    for sentence in sentences.iter().map(|sentence| sentence.trim()).filter(|sentence| !sentence.is_empty()) {
        if count(sentence) <= longest {
            filling.add(sentence);
            continue;
        }
        filling.close();
        for clause in SMALL_PAUSE.split(sentence).flatten().map(str::trim).filter(|clause| !clause.is_empty()) {
            filling.add(clause);
        }
    }
    filling.close();
    filling.done
}

struct Filling {
    done: Vec<String>,
    open: String,
    longest: usize,
}

impl Filling {
    fn close(&mut self) {
        let part = std::mem::take(&mut self.open);
        if !part.trim().is_empty() {
            self.done.push(part.trim().to_owned());
        }
    }

    fn add(&mut self, text: &str) {
        if !fits(count(&self.open), count(text), self.longest) {
            self.close();
            let mut pieces =
                if count(text) > self.longest { between_words(text, self.longest) } else { vec![text.to_owned()] };
            self.open = pieces.pop().unwrap_or_default();
            self.done.append(&mut pieces);
        } else {
            if !self.open.is_empty() {
                self.open.push(' ');
            }
            self.open.push_str(text);
        }
    }
}

fn count(text: &str) -> usize {
    text.chars().count()
}

/// Whether more letters fit into a part, with a space before them.
fn fits(filled: usize, more: usize, longest: usize) -> bool {
    let total = if filled == 0 { more } else { filled + 1 + more };
    let slack = SLACK.min(longest / 8);
    total <= longest || (more <= slack && total <= longest + slack)
}

/// The word without the marks around it, in small letters.
fn bare(word: &str) -> String {
    word.trim_matches(|c| "\"'“”‘’()[]«»…".contains(c)).to_lowercase()
}

fn joins(word: &str) -> bool {
    matches!(word, "và" | "nhưng" | "hoặc" | "song" | "rồi" | "nên" | "vì" | "nếu" | "khi" | "để" | "do" | "bởi")
}

/// Two words that join sentences together and must stay side by side.
fn joins_as_pair(first: &str, second: &str) -> bool {
    match second {
        "khi" => matches!(first, "sau" | "trước" | "trong" | "mỗi" | "đến" | "tới"),
        "nên" | "đến" => first == "cho",
        "vì" => first == "bởi",
        "như" => first == "nếu",
        "nhiên" => first == "tuy",
        "nhưng" => first == "thế",
        "vậy" | "thế" => first == "vì",
        "đó" => matches!(first, "do" | "sau"),
        _ => false,
    }
}

fn counts(word: &str) -> bool {
    const NUMBERS: &str = " không một mốt hai ba bốn tư năm lăm sáu bảy tám chín mười mươi trăm nghìn ngàn triệu tỷ tỉ linh lẻ phẩy chấm ";
    !word.is_empty() && (NUMBERS.contains(&format!(" {word} ")) || word.chars().all(|c| c.is_ascii_digit()))
}

/// Cuts a long part without marks into even pieces, before words like "and" where possible and never inside a number.
fn between_words(part: &str, longest: usize) -> Vec<String> {
    let words: Vec<&str> = WORDS.find_iter(part).flatten().map(|word| word.as_str()).collect();
    let plain: Vec<String> = words.iter().map(|word| bare(word)).collect();
    let length =
        |from: usize, to: usize| words[from..to].iter().map(|word| count(word) + 1).sum::<usize>().saturating_sub(1);
    let (mut pieces, mut start) = (Vec::new(), 0);
    while start < words.len() {
        let rest = length(start, words.len());
        let mut full = start + 1;
        while full < words.len() && length(start, full + 1) <= longest {
            full += 1;
        }
        let end = if rest <= longest || fits(length(start, full), length(full, words.len()), longest) {
            words.len()
        } else {
            let goal = rest as f64 / rest.div_ceil(longest) as f64;
            best_cut(&plain, start, full, longest / 3, |end| length(start, end), goal)
        };
        pieces.push(words[start..end].join(" "));
        start = end;
    }
    pieces
}

/// The best place to cut between `start` and `full`, the nearest to the goal.
fn best_cut(
    words: &[String],
    start: usize,
    full: usize,
    shortest: usize,
    length: impl Fn(usize) -> usize,
    goal: f64,
) -> usize {
    let distance = |end: &usize| (length(*end) as f64 - goal).abs();
    let in_pair = |end: usize| words.get(end).is_some_and(|next| joins_as_pair(&words[end - 1], next));
    let ends = || (start + 1..=full).filter(|end| *end < words.len());
    let nearest = |ends: Vec<usize>| ends.into_iter().min_by(|a, b| distance(a).total_cmp(&distance(b)));
    let natural = |end: &usize| {
        let pair = words.get(end + 1).is_some_and(|second| joins_as_pair(&words[*end], second));
        (joins(&words[*end]) || pair) && !joins(&words[end - 1]) && !in_pair(*end) && length(*end) >= shortest
    };
    let plain = |end: &usize| !in_pair(*end) && !(counts(&words[end - 1]) && counts(&words[*end]));
    nearest(ends().filter(natural).collect()).or_else(|| nearest(ends().filter(plain).collect())).unwrap_or_else(|| {
        let mut end = full;
        while end > start + 1 && in_pair(end) {
            end -= 1;
        }
        end
    })
}

/// Joins parts that are too short with a neighbour, best with one of the same paragraph.
pub fn join_short(parts: &mut Vec<String>, gaps: &mut Vec<Gap>) {
    let length = |part: &String| count(LAUGH.replace_all(part, "").trim());
    while parts.len() > 1 {
        let Some((at, _)) = parts.iter().map(length).enumerate().filter(|(_, n)| *n < SHORTEST).min_by_key(|(_, n)| *n)
        else {
            return;
        };
        let worth =
            |gap: usize, neighbour: usize| (gaps[gap] != Gap::Paragraph, std::cmp::Reverse(count(&parts[neighbour])));
        let behind = (at + 1 < parts.len()).then(|| worth(at, at + 1));
        let before = (at > 0).then(|| worth(at - 1, at - 1));
        let first = if behind >= before { at } else { at - 1 };
        let second = parts.remove(first + 1);
        gaps.remove(first);
        parts[first] = format!("{} {second}", parts[first]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cut_as_in_python() {
        let texts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/vietnamese.json")).unwrap();
        for text in texts["sentences"].as_array().unwrap() {
            let found = sentences(text["text"].as_str().unwrap());
            assert_eq!(serde_json::json!(found), text["sentences"]);
            assert_eq!(serde_json::json!(parts(&found, 80)), text["packed"]);
        }
    }

    #[test]
    fn short_parts_join_a_neighbour_of_their_paragraph() {
        let mut parts = ["Đây là một câu khá dài ở đoạn đầu.", "Ừ.", "Đây là một câu khá dài ở đoạn sau, rất dài."]
            .map(str::to_owned)
            .to_vec();
        let mut gaps = vec![Gap::Sentence, Gap::Paragraph];
        join_short(&mut parts, &mut gaps);
        assert_eq!((parts[0].as_str(), gaps), ("Đây là một câu khá dài ở đoạn đầu. Ừ.", vec![Gap::Paragraph]));
    }
}
