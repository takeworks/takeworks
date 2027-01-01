//! Frame shapes. The short side is always 1080. A new shape goes here and in `apps/ui/src/lib/aspect.ts`.

use std::sync::LazyLock;

/// The shape of the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// Name used on disk and by the UI, such as `9x16`.
    pub code: &'static str,
    /// Width in px.
    pub width: u32,
    /// Height in px.
    pub height: u32,
}

const fn frame(code: &'static str, width: u32, height: u32) -> Frame {
    Frame { code, width, height }
}

const ABOUT_VIDEO: &str = r"(?:videos?|clips?|khung|bản|format|frame|version|ratio|size|kích thước|tỉ lệ|tỷ lệ|khổ|cỡ)";

/// "Make it 3:4", "đổi sang 1:1". "It" is the video, and a score is not something to make.
const TURN_IT: &str = r"\b(?:make|turn|change|switch|convert|crop|reframe|resize)\s+(?:it|this)\s+(?:(?:in)?to\s+)?|\b(?:đổi|chuyển)\s+(?:nó\s+)?(?:sang|thành|qua)\s+";

static RATIO: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(r"(?<![\d:.,/])(18|16|9|4|3|1)\s*[:x/X]\s*(18|16|9|5|4|3|1)(?![\d:/])").unwrap()
});

fn pattern(text: String) -> regex::Regex {
    regex::Regex::new(&format!("(?i){text}")).unwrap()
}

static BEFORE: LazyLock<regex::Regex> =
    LazyLock::new(|| pattern(format!(r"\b{ABOUT_VIDEO}\W+(?:\w+\W+)?$|\b(?:in|theo)\s+$|(?:{TURN_IT})$")));
static AFTER: LazyLock<regex::Regex> = LazyLock::new(|| pattern(format!(r"^\W+(?:\w+\s+)?{ABOUT_VIDEO}\b")));
static AT_TIME: LazyLock<regex::Regex> = LazyLock::new(|| pattern(r"\b(?:at|from|until|lúc|tại|từ|đến)\s+$".into()));
static LANDSCAPE: LazyLock<regex::Regex> = LazyLock::new(|| {
    pattern(format!(
        r"\b{ABOUT_VIDEO}\s+(?:\w+\s+)?ngang\b|\b(?:landscape|horizontal|widescreen)\s+(?:\w+\s+)?{ABOUT_VIDEO}\b|\b{ABOUT_VIDEO}\s+in\s+(?:landscape|widescreen)"
    ))
});
static SQUARE: LazyLock<regex::Regex> =
    LazyLock::new(|| pattern(format!(r"\b{ABOUT_VIDEO}\s+vuông\b|\bsquare\s+(?:\w+\s+)?{ABOUT_VIDEO}\b")));

impl Frame {
    /// Used when nothing else was chosen.
    pub const VERTICAL: Self = frame("9x16", 1080, 1920);
    const LANDSCAPE: Self = frame("16x9", 1920, 1080);
    const SQUARE: Self = frame("1x1", 1080, 1080);
    /// Every shape the app can make.
    pub const ALL: [Self; 8] = [
        Self::VERTICAL,
        Self::LANDSCAPE,
        frame("9x18", 1080, 2160),
        frame("18x9", 2160, 1080),
        Self::SQUARE,
        frame("3x4", 1080, 1440),
        frame("4x3", 1440, 1080),
        frame("4x5", 1080, 1350),
    ];

    /// The shape with this name.
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|frame| frame.code == code)
    }

    /// The shape asked for inside a sentence. It must be about the video: "birds flying across" or
    /// "the score was 4:3" are not requests.
    pub fn requested(text: &str) -> Option<Self> {
        for found in RATIO.captures_iter(text).flatten() {
            let (Some(whole), Some(width), Some(height)) = (found.get(0), found.get(1), found.get(2)) else { continue };
            let Some(frame) = Self::from_code(&format!("{}x{}", width.as_str(), height.as_str())) else { continue };
            // A bare ratio is a direct choice. In a sentence, 9:18 may be a timestamp.
            let before = &text[..whole.start()];
            if whole.as_str().contains(':') && AT_TIME.is_match(before) {
                continue;
            }
            let clear = matches!(frame.code, "16x9" | "9x16") || whole.as_str() == text.trim();
            if clear || BEFORE.is_match(before) || AFTER.is_match(&text[whole.end()..]) {
                return Some(frame);
            }
        }
        if LANDSCAPE.is_match(text) {
            Some(Self::LANDSCAPE)
        } else if SQUARE.is_match(text) {
            Some(Self::SQUARE)
        } else {
            None
        }
    }

    /// Height for each px of width.
    pub fn tallness(self) -> f64 {
        f64::from(self.height) / f64::from(self.width)
    }

    /// `1080x1920`.
    pub fn size(self) -> String {
        format!("{}x{}", self.width, self.height)
    }

    /// `9:16`.
    pub fn ratio(self) -> String {
        self.code.replace('x', ":")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_asked_for_in_many_ways() {
        let asked = |text: &str| Frame::requested(text).map(|frame| frame.code);
        for (text, code) in [
            ("Make it 3:4", "3x4"),
            ("make it 9:16, then export", "9x16"),
            ("Change this to 1:1 please", "1x1"),
            ("Turn it into 4:5", "4x5"),
            ("18:9", "18x9"),
            ("size 18:9", "18x9"),
            ("kích thước 9:18", "9x18"),
            (" 9:18 ", "9x18"),
            ("Đổi sang 18:9 nhé", "18x9"),
            ("Video dọc 9x18", "9x18"),
            ("Make it 9:18, then export", "9x18"),
            ("Đổi sang 3:4 nhé", "3x4"),
            ("chuyển thành 1:1", "1x1"),
        ] {
            assert_eq!(asked(text), Some(code), "{text}");
        }
        for text in [
            "Cut at 9:18",
            "Cut the video at 9:18",
            "Cắt video lúc 9:18",
            "Có tiếng ồn lúc 9:18",
            "The score was 4:3",
            "They made the score 4:3",
            "Mix the paint 3:1",
            "Make it louder at 4:3",
        ] {
            assert_eq!(asked(text), None, "{text}");
        }
    }
}
