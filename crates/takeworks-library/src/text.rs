//! Small text helpers shared by every part of the library.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Lowercase ASCII letters and digits joined by single dashes, accents removed.
///
/// ```
/// assert_eq!(takeworks_library::slug("Đọc Sách, 2 phút!"), "doc-sach-2-phut");
/// ```
pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().replace('đ', "d").nfd().filter(|c| !is_combining_mark(*c)) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

/// Runs of whitespace become one space, then the text is cut to `max` characters.
pub fn one_line(text: &str, max: usize) -> String {
    limit(&text.split_whitespace().collect::<Vec<_>>().join(" "), max)
}

/// The first `max` characters.
pub(crate) fn limit(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// A slug of at most `max` characters that `taken` does not know yet: `name`, `name-2`, `name-3`.
pub(crate) fn free_slug(name: &str, max: usize, taken: impl Fn(&str) -> bool) -> String {
    let base = limit(&slug(name), max).trim_matches('-').to_owned();
    let mut candidate = base.clone();
    let mut n = 2;
    while taken(&candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_drop_accents_and_symbols() {
        assert_eq!(slug("  Sau Doomsday, Người Nhện?  "), "sau-doomsday-nguoi-nhen");
        assert_eq!(slug("ĐƯỜNG"), "duong");
        assert_eq!(slug("日本 !"), "");
    }

    #[test]
    fn free_slugs_count_up() {
        assert_eq!(free_slug("My clip", 32, |s| matches!(s, "my-clip" | "my-clip-2")), "my-clip-3");
        assert_eq!(free_slug("abc def", 4, |_| false), "abc");
    }
}
