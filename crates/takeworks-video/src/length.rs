//! How long the user wants the video.

use std::sync::LazyLock;

use regex::Regex;

const SHORTEST: u64 = 5;
const LONGEST: u64 = 180;

/// Tried in order: the number is about the video, or stands alone as one clause.
static REQUESTS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    let unit = r"(giây|seconds?|secs?|s|phút|minutes?|mins?)\b";
    let video = r"(?:video|clip|short|reel)s?\b";
    let kind = r"(?:long|short|quick|vertical|horizontal|landscape|square|silent|animated|explainer|product|promo)";
    let which = r"(?:ngắn|nhanh|dọc|ngang|vuông|nhỏ)";
    [
        format!(r"(\d+)[\s-]*{unit}[\s-]*(?:{kind}\s+)*{video}"),
        format!(r"{video}[\s,]*(?:{which}[\s,]+)*(?:(?:dài|tầm|khoảng|chừng|of|about|around|under|in|for|is|dưới)\s+)*(\d+)\s*{unit}"),
        format!(
            r"(?:^|[,.;:?!\n(])\s*(?:(?:dài|tầm|khoảng|chừng|dưới|tối đa|about|around|under|max|make it|length|keep it|for)\s+)*(\d+)[\s-]*{unit}(?:\s+(?:thôi|long|max|total|only))?\s*(?:$|[,.;!\n)])"
        ),
        format!(r"^\s*(?:#[\w-]+\s+)*(?:in|trong)\s+(\d+)\s*{unit}\s*:"),
        format!(
            r"\b(?:explain|tell|show|describe|giải thích|kể|nói)\b.{{1,160}}\b(?:in|trong)\s+(\d+)\s*{unit}[\s.!]*$"
        ),
    ]
    .iter()
    .map(|text| Regex::new(&format!("(?i){text}")).unwrap())
    .collect()
});

/// Seconds asked for, when the number is about the video itself. "Light takes eight minutes" does not count.
pub fn requested_seconds(text: &str) -> Option<u64> {
    let found = REQUESTS.iter().find_map(|request| request.captures(text))?;
    let is_minutes = found[2].to_lowercase().starts_with(['p', 'm']);
    // a number too long to read is far past the longest video anyway
    let amount = found[1].parse::<u64>().unwrap_or(LONGEST);
    Some(amount.saturating_mul(if is_minutes { 60 } else { 1 }).clamp(SHORTEST, LONGEST))
}

#[cfg(test)]
mod tests {
    use super::requested_seconds;

    #[test]
    fn a_length_is_found_next_to_the_kind_of_video() {
        for (text, seconds) in [
            ("Vì sao mật ong không hỏng? Video ngắn khoảng 12 giây, tiếng Việt.", 12),
            ("làm video dọc 20 giây về trà", 20),
            ("A 7 second silent video about rain", 7),
            ("make a 30-second product video", 30),
            ("a 1 minute long vertical video", 60),
        ] {
            assert_eq!(requested_seconds(text), Some(seconds), "{text}");
        }
        for text in ["Light takes eight minutes", "Video ngắn về 12 con giáp", "Why a 5 second rule is wrong"] {
            assert_eq!(requested_seconds(text), None, "{text}");
        }
    }
}
