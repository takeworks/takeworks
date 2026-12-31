//! Small helpers for text.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

/// Whether two lines differ only in their numbers, and have some.
pub(crate) fn is_same_but_numbers(a: &str, b: &str) -> bool {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
    NUMBER.is_match(a) && NUMBER.replace_all(a, "0") == NUMBER.replace_all(b, "0")
}

/// Words alone, to compare texts: no case, no signs.
pub(crate) fn bare(text: &str) -> String {
    let text: String = text.nfkc().flat_map(char::to_lowercase).collect();
    let is_word = |c: char| c.is_alphanumeric() || unicode_normalization::char::is_combining_mark(c);
    text.split(|c| !is_word(c)).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ")
}

/// The first `max` characters.
pub(crate) fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Text the user typed: one form of every letter, no space around it, at most `max` characters.
pub(crate) fn typed(text: &str, max: usize) -> String {
    let text: String = text.nfc().collect();
    cut(text.trim(), max)
}

/// The same on one line.
pub(crate) fn typed_line(text: &str, max: usize) -> String {
    let text: String = text.nfc().collect();
    cut(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// "1 line", "3 lines".
pub(crate) fn counted(count: usize, thing: &str) -> String {
    format!("{count} {thing}{}", if count == 1 { "" } else { "s" })
}
