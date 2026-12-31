//! Which language a text is in, and which one a video or a conversation should use.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// A language the app works in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    /// English.
    #[default]
    #[serde(rename = "en")]
    English,
    /// Vietnamese.
    #[serde(rename = "vi")]
    Vietnamese,
}

/// Letters only Vietnamese uses.
const LETTERS: &str = "ăđơưạảấầẩẫậắằẳẵặẹẻẽếềểễệỉĩịọỏốồổỗộớờởỡợụủũứừửữựỳỵỷỹ";
/// Common words as people type them without accents.
const PLAIN_WORDS: [&str; 32] = [
    "lam", "cho", "duoc", "khong", "nhe", "giup", "toi", "minh", "cai", "nay", "voi", "nua", "di", "roi", "doan",
    "phut", "giay", "sua", "them", "bo", "hay", "ve", "cua", "la", "dung", "nhu", "vay", "vi", "sao", "nuoc", "nguoi",
    "tai",
];

static NOT_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+|(^|\s)[#@]\S+").unwrap());
static ASKS_ENGLISH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(bằng|bản|giọng|lời) tiếng anh|\bin english\b").unwrap());
static ASKS_VIETNAMESE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(bằng|bản|giọng|lời) tiếng việt|\bin vietnamese\b").unwrap());

impl Language {
    /// Reads the language from the text. `None` when it does not tell: only a link, a name, "ok".
    pub fn detect(text: &str) -> Option<Self> {
        let text: String = text.nfc().collect();
        let text = NOT_WORDS.replace_all(&text, " ");
        let lower = text.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()).collect();
        let known = |word: &str| PLAIN_WORDS.contains(&word);
        let accented = |word: &&str| {
            let plain: String = word.nfd().filter(|c| !is_combining_mark(*c)).collect();
            plain != **word && known(&plain)
        };
        let plain_words = words.iter().filter(|word| known(word)).count();
        if lower.chars().any(|c| LETTERS.contains(c))
            || words.iter().any(accented)
            || plain_words >= 2 && plain_words as f64 >= words.len() as f64 * 0.4
        {
            return Some(Self::Vietnamese);
        }
        (words.len() >= 2 && text.is_ascii()).then_some(Self::English)
    }

    /// The language a new video should speak: as asked, else the language of the idea, else the app's own.
    pub fn for_video(idea: &str, app: Self) -> Self {
        let lower: String = idea.nfc().collect::<String>().to_lowercase();
        if ASKS_ENGLISH.is_match(&lower) {
            Self::English
        } else if ASKS_VIETNAMESE.is_match(&lower) {
            Self::Vietnamese
        } else {
            Self::detect(&lower).unwrap_or(app)
        }
    }

    /// Its English name, as the prompts say it.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Vietnamese => "Vietnamese",
        }
    }

    /// Whether this is English.
    pub fn is_english(self) -> bool {
        self == Self::English
    }
}
