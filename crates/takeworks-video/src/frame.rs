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

const ABOUT_VIDEO: &str = r"(?:videos?|clips?|khung|bản|format|frame|version|ratio|tỉ lệ|tỷ lệ|khổ|cỡ)";

/// "Make it 3:4", "đổi sang 1:1". "It" is the video, and a score is not something to make.
const TURN_IT: &str = r"\b(?:make|turn|change|switch|convert|crop|reframe|resize)\s+(?:it|this)\s+(?:(?:in)?to\s+)?|\b(?:đổi|chuyển)\s+(?:nó\s+)?(?:sang|thành|qua)\s+";

static RATIO: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(r"(?<![\d:.,/])(16|9|4|3|1)\s*[:x/X]\s*(16|9|5|4|3|1)(?![\d:/])").unwrap()
});

fn pattern(text: String) -> regex::Regex {
    regex::Regex::new(&format!("(?i){text}")).unwrap()
}

static BEFORE: LazyLock<regex::Regex> =
    LazyLock::new(|| pattern(format!(r"\b{ABOUT_VIDEO}\W+(?:\w+\W+)?$|\b(?:in|theo)\s+$|(?:{TURN_IT})$")));
static AFTER: LazyLock<regex::Regex> = LazyLock::new(|| pattern(format!(r"^\W+(?:\w+\s+)?{ABOUT_VIDEO}\b")));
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
    pub const ALL: [Self; 6] = [
        Self::VERTICAL,
        Self::LANDSCAPE,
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
            // nothing but a video is described as 16:9
            let clear = matches!(frame.code, "16x9" | "9x16");
            if clear || BEFORE.is_match(&text[..whole.start()]) || AFTER.is_match(&text[whole.end()..]) {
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
            ("Đổi sang 3:4 nhé", "3x4"),
            ("chuyển thành 1:1", "1x1"),
        ] {
            assert_eq!(asked(text), Some(code), "{text}");
        }
        for text in ["The score was 4:3", "They made the score 4:3", "Mix the paint 3:1", "Make it louder at 4:3"] {
            assert_eq!(asked(text), None, "{text}");
        }
    }
}
