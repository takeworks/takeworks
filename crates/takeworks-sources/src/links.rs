//! Links in what the user wrote.

use std::sync::LazyLock;

use regex::Regex;
use reqwest::Url;

const MAX_LINKS: usize = 4;
const ENDINGS: [char; 9] = ['.', ',', ';', ':', '!', '?', ')', ']', '}'];

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s<>"']+"#).unwrap());
static YOUTUBE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^https?://(?:[\w-]+\.)?(?:youtube\.com/(?:watch|shorts|live|embed)|youtu\.be/)").unwrap()
});
/// An address typed without `https://`, such as `knowns.sh`.
static BARE_ADDRESS: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(concat!(
        r"(?i)(?<![\w@/.:#-])((?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+",
        r"(?:com|net|org|io|sh|dev|app|ai|co|vn|me|xyz|so|tv|gg|design|studio|cloud|tech|store|shop|site)",
        r"(?:/[\w./?=&%#-]*)?)(?![\w@-])"
    ))
    .unwrap()
});

/// The first few links in a text, full ones first.
pub fn links(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut add = |link: String| {
        if !found.contains(&link) {
            found.push(link);
        }
    };
    for link in LINK.find_iter(text) {
        add(link.as_str().trim_end_matches(ENDINGS).to_owned());
    }
    // a text too tangled for the pattern has no address to find
    let rest = LINK.replace_all(text, " ");
    for link in BARE_ADDRESS.find_iter(rest.as_ref()).map_while(Result::ok) {
        add(format!("https://{}", link.as_str().trim_end_matches(ENDINGS)));
    }
    found.truncate(MAX_LINKS);
    found
}

/// Whether a link leads to one YouTube video.
pub fn is_youtube(link: &str) -> bool {
    YOUTUBE.is_match(link)
}

/// Where a reference video can come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    /// YouTube.
    YouTube,
    /// TikTok.
    TikTok,
    /// Instagram.
    Instagram,
}

impl Site {
    /// The site a link belongs to, judged by its host and nothing else.
    pub fn of(link: &str) -> Option<Self> {
        let url = Url::parse(link).ok()?;
        if url.scheme() != "https" || url.port().is_some() {
            return None;
        }
        let host = url.host_str()?;
        let sites = [
            ("youtube.com", Self::YouTube),
            ("youtu.be", Self::YouTube),
            ("tiktok.com", Self::TikTok),
            ("instagram.com", Self::Instagram),
        ];
        let is_at = |name: &str| host.strip_suffix(name).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'));
        sites.into_iter().find(|(name, _)| is_at(name)).map(|(_, site)| site)
    }

    /// Its name as shown.
    pub fn name(self) -> &'static str {
        match self {
            Self::YouTube => "YouTube",
            Self::TikTok => "TikTok",
            Self::Instagram => "Instagram",
        }
    }
}
