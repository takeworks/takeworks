//! Text helpers shared by the layers.

use std::borrow::Cow;

/// Text made safe for HTML, attributes included.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            c => out.push(c),
        }
    }
    out
}

pub(crate) fn unescape(text: &str) -> Cow<'_, str> {
    html_escape::decode_html_entities(text)
}

/// Letters, digits and `_` only, lowercase, to compare words however they are written.
pub(crate) fn bare(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || *c == '_').collect()
}

/// Rounded to `digits` decimals.
pub(crate) fn round(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// Rounded to a whole number, halves to the even one.
#[allow(clippy::cast_possible_truncation, reason = "sizes in px")]
pub(crate) fn px(value: f64) -> i64 {
    value.round_ties_even() as i64
}
