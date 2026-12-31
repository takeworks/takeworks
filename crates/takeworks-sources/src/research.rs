//! Finds pages about a topic. An agent only suggests addresses: the text of a source is always what
//! the page itself says.

use std::{collections::HashSet, fmt::Write as _};

use futures_util::{StreamExt, stream};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Error, Result, Web,
    article::{Article, keywords},
    cut, object_in,
};

/// Pages opened at once.
const AT_ONCE: usize = 6;
const MAX_SUGGESTED: usize = 10;
/// Letters kept of a page that was found, and of one the user gave.
const FOUND_LENGTH: usize = 1500;
const GIVEN_LENGTH: usize = 12_000;
/// With less text than this, a page has nothing to tell.
const MIN_LENGTH: usize = 200;
const ENCYCLOPEDIA: &str = "https://en.wikipedia.org";
const IN_PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'_').remove(b'.').remove(b'-').remove(b'~').remove(b'/');

/// Something a video is based on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    /// Address.
    pub url: String,
    /// Name of the page.
    pub title: String,
    /// What it says about the topic.
    pub text: String,
}

/// A page an agent suggested.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Suggestion {
    /// Address.
    pub url: String,
    /// Name of the page, as the agent remembers it.
    pub title: String,
    /// Words to look for on the page.
    pub origin: String,
}

/// What an agent found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Suggestions {
    /// Words to look up in an encyclopedia.
    pub words: String,
    /// Pages worth opening.
    pub pages: Vec<Suggestion>,
}

/// Asks an agent to search the web. `unreadable` are pages it suggested before that could not be read.
pub fn search_question(topic: &str, unreadable: &[String]) -> String {
    let mut again = String::new();
    if !unreadable.is_empty() {
        let mut pages: Vec<&str> = unreadable.iter().map(String::as_str).collect();
        pages.sort_unstable();
        pages.truncate(12);
        let _ = write!(again, "These pages could not be read, find others: {}", pages.join(", "));
    }
    format!(
        r#"Find sources online for a short video about: "{topic}".
Search 3 times, each with one English query aimed at a different thing to check. Prefer research, official bodies, universities, encyclopedias and trusted newspapers. Avoid forums, shops, videos and PDF files. No need to open the pages, the app opens and reads them.
{again}
Return only JSON, at most 10 pages, most trustworthy first: {{"wiki": "2 to 4 English words to look up in an encyclopedia", "sources": [{{"url": "full address", "title": "...", "origin": "English keywords of what to look at on the page"}}]}}"#
    )
}

/// A field of an agent's answer as text, whatever it put there.
fn text_of(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

impl Suggestions {
    /// Reads the answer to [`search_question`]. Pages in `known` are left out. `words` is what to look
    /// up when the answer does not say.
    pub fn read(answer: &str, known: &[String], words: &str) -> Self {
        let answer = object_in(answer).unwrap_or_default();
        let said = text_of(&answer["wiki"]);
        let pages = answer["sources"].as_array().into_iter().flatten().filter(|page| page.is_object());
        let pages = pages.map(|page| Suggestion {
            url: text_of(&page["url"]),
            title: text_of(&page["title"]),
            origin: text_of(&page["origin"]),
        });
        Self {
            words: cut(if said.is_empty() { words } else { &said }, 80),
            pages: pages.filter(|p| p.url.starts_with("http") && !known.contains(&p.url)).take(MAX_SUGGESTED).collect(),
        }
    }
}

/// Reads one page. `None` when it cannot be read or says too little about the topic.
async fn read_page(web: &Web, page: Suggestion, mut topic: HashSet<String>) -> Option<Source> {
    let found = web.open(&page.url).await.ok()?;
    let article = Article::read(&found.text);
    topic.extend(keywords(&page.origin));
    let text = article.about(&topic, FOUND_LENGTH);
    let title = [article.title, cut(&page.title, 160)].into_iter().find(|title| !title.is_empty());
    let title = title.unwrap_or_else(|| found.url.clone());
    (text.chars().count() >= MIN_LENGTH).then_some(Source { url: found.url, title, text })
}

/// Opens every page and keeps what each says about the topic. Pages that cannot be read are left out.
pub async fn read_pages(web: &Web, suggestions: Suggestions) -> Vec<Source> {
    let topic = keywords(&suggestions.words);
    let pages = suggestions.pages.into_iter().map(|page| read_page(web, page, topic.clone()));
    let pages: Vec<_> = pages.collect();
    stream::iter(pages).buffered(AT_ONCE).filter_map(async |source| source).collect().await
}

/// Up to three articles from Wikipedia.
pub async fn encyclopedia(web: &Web, words: &str) -> Vec<Source> {
    let query = utf8_percent_encode(words, NON_ALPHANUMERIC);
    let search = format!("{ENCYCLOPEDIA}/w/api.php?action=query&list=search&srsearch={query}&srlimit=3&format=json");
    let Ok(found) = web.open(&search).await else { return Vec::new() };
    read_pages(web, articles(&found.text, words)).await
}

fn articles(answer: &str, words: &str) -> Suggestions {
    let answer: Value = serde_json::from_str(answer).unwrap_or_default();
    let titles = answer["query"]["search"].as_array().into_iter().flatten().filter_map(|found| found["title"].as_str());
    let page = |title: &str| Suggestion {
        url: format!("{ENCYCLOPEDIA}/wiki/{}", utf8_percent_encode(&title.replace(' ', "_"), IN_PATH)),
        title: html_escape::decode_html_entities(title).into_owned(),
        origin: String::new(),
    };
    Suggestions { words: words.to_owned(), pages: titles.map(page).collect() }
}

/// Reads a page the user gave. It is the main source, so failing to read it is an error.
pub async fn read_link(web: &Web, link: &str) -> Result<Source> {
    let unreadable = || Error::UnreadablePage(cut(link, 120));
    let page = web.open(link).await.map_err(|_| unreadable())?;
    let article = Article::read(&page.text);
    let text = article.passages.join("\n");
    if text.chars().count() < MIN_LENGTH {
        return Err(unreadable());
    }
    let text = cut(format!("{}\n{text}", article.introduction).trim(), GIVEN_LENGTH);
    let title = if article.title.is_empty() { link.to_owned() } else { article.title };
    Ok(Source { url: page.url, title, text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::tests::serve;

    const TEXT: &str = "<title>Ice</title><p>Ice floats because freezing water swells by about nine percent as its crystals form.</p><p>Nothing here about that, only a long and winding remark on the weather of last week in town.</p><p>That makes ice less dense than the water around it, so an ice cube stays at the top of the glass.</p><p>Ice also covers lakes in winter, which keeps the water under it liquid.</p>";

    #[tokio::test]
    async fn keeps_only_what_pages_say_about_the_topic() {
        let server = serve(|path| match path {
            "/ice" => (200, "text/html", TEXT.into()),
            "/empty" => (200, "text/html", b"<p>Too short</p>".to_vec()),
            _ => (500, "text/html", Vec::new()),
        })
        .await;
        let page = |path: &str| Suggestion { url: format!("{server}{path}"), ..Suggestion::default() };
        let pages = ["broken", "ice", "empty"].map(page).to_vec();
        let found = read_pages(&Web::for_tests(), Suggestions { words: "floating ice".into(), pages }).await;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Ice");
        assert!(found[0].text.starts_with("Ice floats") && !found[0].text.contains("weather"));

        let given = read_link(&Web::for_tests(), &format!("{server}ice")).await.unwrap();
        assert!(given.text.contains("weather"), "a page the user gave is read whole");
        let failed = read_link(&Web::for_tests(), &format!("{server}empty")).await;
        assert!(matches!(failed, Err(Error::UnreadablePage(_))));
    }

    #[tokio::test]
    async fn a_given_page_begins_with_what_it_says_about_itself() {
        const APPS: &str = r#"<title>Apps</title><meta name="description" content="A collection of good apps.">
            <h1><b>627</b> apps your Mac deserves.</h1>
            <p>Every one of the many apps on this page was tried for a week before it was put on the list, and all of them
            are still made by somebody who answers letters and fixes what is broken in a day or two.</p>
            <p>The list is read again every month. An app that no longer opens, that asks for much more money than before or
            that was sold to somebody who fills it with advertising is taken off, and the page says when and why.</p>"#;
        let server = serve(|_| (200, "text/html", APPS.into())).await;
        let source = read_link(&Web::for_tests(), &server).await.unwrap();
        assert!(
            source.text.starts_with("627 apps your Mac deserves.\nA collection of good apps.\nEvery one"),
            "{}",
            source.text
        );
    }

    #[test]
    fn article_addresses_and_names() {
        let answer = r#"{"query": {"search": [{"title": "Ice (band) &amp; Đá"}]}}"#;
        let found = articles(answer, "ice");
        assert_eq!(found.pages[0].url, "https://en.wikipedia.org/wiki/Ice_%28band%29_%26amp%3B_%C4%90%C3%A1");
        assert_eq!(found.pages[0].title, "Ice (band) & Đá");
        assert!(articles("nonsense", "ice").pages.is_empty());
    }
}
