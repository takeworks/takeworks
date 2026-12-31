//! The readable text of a web page, and the parts of it that matter for a topic.

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use scraper::{Html, Node, Selector};

/// Parts of a page that are not its text.
const SKIPPED: [&str; 13] = [
    "script", "style", "noscript", "nav", "footer", "header", "aside", "form", "svg", "button", "select", "template",
    "title",
];
/// Elements that start and end a passage.
const BLOCKS: [&str; 17] = [
    "p",
    "li",
    "h1",
    "h2",
    "h3",
    "h4",
    "td",
    "th",
    "blockquote",
    "dd",
    "dt",
    "figcaption",
    "div",
    "section",
    "article",
    "br",
    "tr",
];
/// Words that say nothing about a topic.
const EMPTY_WORDS: [&str; 36] = [
    "the", "and", "for", "are", "was", "why", "how", "what", "does", "did", "with", "from", "that", "this", "who",
    "when", "into", "have", "has", "can", "you", "your", "của", "và", "các", "những", "một", "cho", "với", "không",
    "được", "khi", "sao", "thế", "nào", "làm",
];
/// Shorter passages are menus, buttons and captions.
const MIN_PASSAGE: usize = 60;
const MAX_TITLE: usize = 160;

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w{3,}").unwrap());

/// A page without its decoration.
#[derive(Debug, PartialEq)]
pub(crate) struct Article {
    pub title: String,
    /// Its heading and what it says about itself.
    pub introduction: String,
    pub passages: Vec<String>,
}

fn tidy(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Article {
    pub(crate) fn read(page: &str) -> Self {
        use scraper::node::Element;
        let document = Html::parse_document(page);
        let title = Selector::parse("title").ok();
        let title = title.and_then(|title| Some(document.select(&title).next()?.text().collect::<String>()));
        // most pages say here in a sentence or two what they are
        let heading = Selector::parse("h1").ok();
        let heading = heading.and_then(|h1| Some(document.select(&h1).next()?.text().collect::<String>()));
        let description = Selector::parse("meta[name=description]").ok();
        let description =
            description.and_then(|meta| document.select(&meta).next()?.attr("content").map(str::to_owned));
        let introduction = [heading, description].into_iter().flatten().map(|text| tidy(&text));
        let introduction = introduction.filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
        let mut passages = vec![String::new()];
        let mut skipped = 0;
        let is_in = |element: &Element, names: &[&str]| names.contains(&element.name());
        for edge in document.root_element().traverse() {
            use ego_tree::iter::Edge::{Close, Open};
            let (node, opens) = match edge {
                Open(node) => (node, true),
                Close(node) => (node, false),
            };
            match node.value() {
                Node::Element(element) if is_in(element, &SKIPPED) => skipped += if opens { 1 } else { -1 },
                Node::Element(element) if skipped == 0 && is_in(element, &BLOCKS) => passages.push(String::new()),
                Node::Text(text) if opens && skipped == 0 => {
                    if let Some(last) = passages.last_mut() {
                        last.push_str(text);
                    }
                }
                _ => {}
            }
        }
        let mut seen = HashSet::new();
        let passages = passages.iter().map(|passage| tidy(passage));
        let passages = passages.filter(|p| p.chars().count() >= MIN_PASSAGE && p.contains(' '));
        Self {
            title: crate::cut(&tidy(&title.unwrap_or_default()), MAX_TITLE),
            introduction,
            passages: passages.filter(|passage| seen.insert(passage.clone())).collect(),
        }
    }

    /// The passages closest to a topic, in the order of the page, up to about `max` letters.
    pub(crate) fn about(&self, keywords: &HashSet<String>, max: usize) -> String {
        let starts: Vec<Regex> = keywords
            .iter()
            .filter_map(|word| Regex::new(&format!(r"\b{}", regex::escape(&crate::cut(word, 6)))).ok())
            .collect();
        // a number is half a reason: facts often carry one
        let score = |passage: &String| {
            let text = passage.to_lowercase();
            2 * starts.iter().filter(|start| start.is_match(&text)).count()
                + usize::from(text.chars().any(char::is_numeric))
        };
        let mut ranked: Vec<(usize, usize)> = self.passages.iter().map(score).enumerate().collect();
        ranked.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        let (mut kept, mut length) = (Vec::new(), 0);
        for (place, score) in ranked {
            if score == 0 || length >= max {
                break;
            }
            let passage = &self.passages[place];
            kept.push((place, crate::cut(passage, max - length)));
            length += passage.chars().count() + 1;
        }
        kept.sort_by_key(|(place, _)| *place);
        kept.into_iter().map(|(_, passage)| passage).collect::<Vec<_>>().join("\n")
    }
}

/// The words of a text that say what it is about.
pub(crate) fn keywords(text: &str) -> HashSet<String> {
    let text = text.to_lowercase();
    WORD.find_iter(&text).map(|word| word.as_str()).filter(|w| !EMPTY_WORDS.contains(w)).map(str::to_owned).collect()
}
