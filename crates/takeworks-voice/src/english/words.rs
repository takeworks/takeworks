//! Cuts English text into words and marks, with the rules of spaCy's small English model.

use std::{collections::HashMap, path::Path};

use fancy_regex::Regex;
use rmpv::Value;

use crate::{
    Result,
    files::{damaged, entry, message_pack},
};

/// The key of a token's text in the rules.
const TEXT: u64 = 65;
/// The key of a token's plain spelling in the rules.
const NORM: u64 = 67;

/// A word or mark of a sentence.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// The text as written.
    pub text: String,
    /// Its plain spelling when a rule gives one, as in "ca" for "can".
    pub norm: Option<String>,
    /// A space follows.
    pub space: bool,
}

impl Word {
    fn new(text: &str) -> Self {
        Self { text: text.to_owned(), norm: None, space: false }
    }
}

/// The rules for cutting text.
#[derive(Debug)]
pub struct Rules {
    prefix: Regex,
    suffix: Regex,
    infix: Regex,
    link: Regex,
    exceptions: HashMap<String, Vec<Word>>,
    /// Exceptions that the other rules cut apart, as the pieces they leave.
    broken: Vec<Vec<String>>,
}

impl Rules {
    /// Reads the rules from the model's `tokenizer` file.
    pub fn open(path: &Path) -> Result<Self> {
        let file = message_pack(path)?;
        let pattern = |name: &str| {
            let text = entry(&file, name)
                .and_then(Value::as_str)
                .ok_or_else(|| damaged(path, format!("{name} is missing")))?;
            Regex::new(text.trim_start_matches("(?u)")).map_err(|e| damaged(path, e))
        };
        let exceptions = entry(&file, "exceptions")
            .and_then(Value::as_map)
            .ok_or_else(|| damaged(path, "exceptions are missing"))?;
        let exceptions: Option<_> =
            exceptions.iter().map(|(text, words)| Some((text.as_str()?.to_owned(), exception(words)?))).collect();
        let mut rules = Self {
            prefix: pattern("prefix_search")?,
            suffix: pattern("suffix_search")?,
            infix: pattern("infix_finditer")?,
            link: pattern("url_match")?,
            exceptions: exceptions.ok_or_else(|| damaged(path, "an exception cannot be read"))?,
            broken: Vec::new(),
        };
        rules.broken = rules.broken_exceptions();
        Ok(rules)
    }

    fn broken_exceptions(&self) -> Vec<Vec<String>> {
        let cut = |text: &str| {
            text.contains(' ') || [&self.prefix, &self.infix, &self.suffix].iter().any(|rule| length(rule, text) > 0)
        };
        let texts = self.exceptions.keys().filter(|text| cut(text));
        texts.map(|text| self.split(text, false).into_iter().map(|word| word.text).collect()).collect()
    }

    /// The words of a text.
    pub fn words(&self, text: &str) -> Vec<Word> {
        self.mend(self.split(text, true))
    }

    /// Cuts at spaces first. One space between words belongs to the word before it, other space is a word of its own.
    fn split(&self, text: &str, exceptions: bool) -> Vec<Word> {
        let mut words: Vec<Word> = Vec::new();
        let mut start = 0;
        let Some(mut in_space) = text.chars().next().map(char::is_whitespace) else { return words };
        for (at, letter) in text.char_indices() {
            if letter.is_whitespace() == in_space {
                continue;
            }
            if start < at {
                self.cut(&text[start..at], exceptions, &mut words);
            }
            start = at;
            if letter == ' ' {
                if let Some(word) = words.last_mut() {
                    word.space = true;
                }
                start += 1;
            }
            in_space = !in_space;
        }
        if start < text.len() {
            self.cut(&text[start..], exceptions, &mut words);
            if let Some(word) = words.last_mut() {
                word.space = text.ends_with(' ') && !in_space;
            }
        }
        words
    }

    /// Cuts marks off both ends of a piece without spaces, then looks inside it.
    fn cut(&self, piece: &str, exceptions: bool, words: &mut Vec<Word>) {
        let exception = |text: &str| self.exceptions.get(text).filter(|_| exceptions);
        if let Some(found) = exception(piece) {
            return words.extend(found.iter().cloned());
        }
        let (mut rest, mut ends) = (piece, Vec::new());
        while !rest.is_empty() && exception(rest).is_none() {
            let front = length(&self.prefix, rest);
            let (prefix, without_front) = rest.split_at(front);
            if front > 0 && exception(without_front).is_some() {
                words.push(Word::new(prefix));
                rest = without_front;
                break;
            }
            let back = length(&self.suffix, without_front);
            let (without_back, suffix) = rest.split_at(rest.len() - back);
            if back > 0 && exception(without_back).is_some() {
                ends.push(Word::new(suffix));
                rest = without_back;
                break;
            }
            if front == 0 && back == 0 {
                break;
            }
            if front > 0 {
                words.push(Word::new(prefix));
            }
            if back > 0 {
                ends.push(Word::new(suffix));
            }
            rest = &rest[front..rest.len() - back];
        }
        match exception(rest) {
            Some(found) => words.extend(found.iter().cloned()),
            None if rest.is_empty() => {}
            None if self.link.is_match(rest).unwrap_or_default() => words.push(Word::new(rest)),
            None => self.cut_inside(rest, words),
        }
        words.extend(ends.into_iter().rev());
    }

    /// Cuts at the marks inside a piece, as in "state-of-the-art".
    fn cut_inside(&self, piece: &str, words: &mut Vec<Word>) {
        let mut start = 0;
        for mark in self.infix.find_iter(piece).flatten().filter(|mark| mark.start() != 0) {
            words.extend(
                [&piece[start..mark.start()], mark.as_str()].into_iter().filter(|text| !text.is_empty()).map(Word::new),
            );
            start = mark.end();
        }
        words.extend(Some(&piece[start..]).filter(|text| !text.is_empty()).map(Word::new));
    }

    /// Puts exceptions such as ":)" together again when they were cut apart in the middle of a piece.
    fn mend(&self, words: Vec<Word>) -> Vec<Word> {
        let matches = |at: usize, pieces: &Vec<String>| {
            words
                .get(at..at + pieces.len())
                .is_some_and(|found| found.iter().zip(pieces).all(|(word, piece)| word.text == *piece))
        };
        let mut found: Vec<_> = (0..words.len())
            .flat_map(|at| {
                self.broken.iter().filter(move |pieces| matches(at, pieces)).map(move |pieces| at..at + pieces.len())
            })
            .collect();
        found.sort_by_key(|span| (std::cmp::Reverse(span.len()), span.start));
        let mut taken = vec![false; words.len()];
        let mut chosen = HashMap::new();
        for span in found {
            if !taken[span.start] && !taken[span.end - 1] {
                chosen.insert(span.start, span.end);
            }
            taken[span].fill(true);
        }
        let (mut mended, mut at) = (Vec::with_capacity(words.len()), 0);
        while at < words.len() {
            let end = chosen.get(&at).copied().unwrap_or(at + 1);
            let last = &words[end - 1];
            match self.exceptions.get(&text_of(&words[at..end])).filter(|_| chosen.contains_key(&at)) {
                Some(rule) => {
                    mended.extend(rule.iter().cloned());
                    if let Some(word) = mended.last_mut() {
                        word.space = last.space;
                    }
                }
                None => mended.extend_from_slice(&words[at..end]),
            }
            at = end;
        }
        mended
    }
}

fn exception(words: &Value) -> Option<Vec<Word>> {
    let value = |word: &Value, key: u64| {
        word.as_map()?
            .iter()
            .find(|(name, _)| name.as_u64() == Some(key))
            .and_then(|(_, value)| value.as_str())
            .map(str::to_owned)
    };
    words
        .as_array()?
        .iter()
        .map(|word| Some(Word { text: value(word, TEXT)?, norm: value(word, NORM), space: false }))
        .collect()
}

/// How much of the text a rule takes. A text that is too hard for the rule is left whole.
fn length(rule: &Regex, text: &str) -> usize {
    rule.find(text).ok().flatten().map_or(0, |found| found.as_str().len())
}

/// The words as they were written, without the space behind the last one.
fn text_of(words: &[Word]) -> String {
    let mut text = String::new();
    for (at, word) in words.iter().enumerate() {
        text.push_str(&word.text);
        if word.space && at + 1 < words.len() {
            text.push(' ');
        }
    }
    text
}
