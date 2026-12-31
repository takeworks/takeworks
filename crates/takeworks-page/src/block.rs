//! A marked block at the end of the page.

use regex::Regex;

/// Matches a block named `name` together with the line break before it.
pub(crate) fn pattern(name: &str) -> Regex {
    Regex::new(&format!(r"(?s)\n?<!--{name}-->.*?<!--/{name}-->")).unwrap()
}

/// Puts text just before the end of the body, or at the end when the page has no such tag.
pub(crate) fn insert_at_end(page: &str, block: &str) -> String {
    const END: &[u8] = b"</body>";
    let end = page.as_bytes().windows(END.len()).rposition(|part| part.eq_ignore_ascii_case(END));
    let (before, after) = page.split_at(end.unwrap_or(page.len()));
    format!("{before}{block}{after}")
}
