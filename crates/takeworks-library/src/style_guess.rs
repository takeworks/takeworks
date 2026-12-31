//! Quick guesses about a style, used until an agent has read the lines.

use std::sync::LazyLock;

use regex::Regex;

use crate::{Snapshot, text::limit};

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

static ECHO: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:echo\w*|reverb\w*|vang|dội)\b"));
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\btên\b[^,.;]{0,50}?\b(?:kênh|project)\b|\bchannel(?:'s)?\s+name\b|\bname of the channel\b")
});
static REFUSED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\b(?:không|đừng|chớ|bỏ|tắt|no|not|never|don'?t|without|avoid|remove)\b(?:\s+\w+){0,3}\s*$")
});
static CLAUSE_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[,.;:]|\bnhưng\b|\bbut\b").unwrap());
static NOT_THE_VOICE: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(nhạc|music|vang danh|tiếng động|sfx)\b"));
static ABOUT_SPEECH: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(lời|đọc|nói|nhắc|say|voice|narrat\w*|mention)\b"));
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"[“"']([^”"']{1,40})[”"']"#).unwrap());
static ON_SCREEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"hiện trên hình|on[- ]screen|on the screen"));

/// A clause that mentions something, and whether that very clause refuses it.
struct Hit<'a> {
    line: &'a str,
    clause: &'a str,
    refused: bool,
}

impl Snapshot {
    /// Clauses that mention a pattern. The last line comes first, and own lines before shared ones.
    fn mentions<'a>(&'a self, what: &'a Regex) -> impl Iterator<Item = Hit<'a>> {
        self.rules.iter().rev().chain(self.shared.iter().rev()).flat_map(move |line| {
            CLAUSE_END.split(line).filter_map(move |clause| {
                let found = what.find(clause)?;
                Some(Hit { line, clause, refused: REFUSED.is_match(&clause[..found.start()]) })
            })
        })
    }

    /// Whether the voice should echo.
    pub fn asks_echo(&self) -> bool {
        self.mentions(&ECHO).find(|hit| !NOT_THE_VOICE.is_match(hit.clause)).is_some_and(|hit| !hit.refused)
    }

    /// The channel name to show on screen, empty for none.
    pub fn channel_name(&self) -> String {
        // a line about the narration is not about the picture
        if let Some(hit) = self.mentions(&NAME).find(|hit| !ABOUT_SPEECH.is_match(hit.clause)) {
            let quoted = QUOTED.captures(hit.line).map(|found| found[1].to_owned());
            return if hit.refused { String::new() } else { limit(&quoted.unwrap_or_else(|| self.name.clone()), 40) };
        }
        let on_screen = self.mentions(&NAME).any(|hit| ON_SCREEN.is_match(hit.line));
        if on_screen { limit(&self.name, 40) } else { String::new() }
    }
}
