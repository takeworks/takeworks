//! For each sentence that states a fact: which source says so, and where. A quote only counts when it
//! really is in the source.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::{Source, cut};

/// A shorter quote could be in any text.
const MIN_QUOTE: usize = 25;
const MAX_QUOTE: usize = 400;
const MAX_QUOTES: usize = 3;

static NOT_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\W_]+").unwrap());

/// Where a sentence comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Citation {
    /// The sentence as spoken.
    pub sentence: String,
    /// Whether it states something that can be checked.
    #[serde(default)]
    pub needs: bool,
    /// What supports it.
    #[serde(default)]
    pub sources: Vec<Quote>,
}

/// A passage that supports a sentence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    /// Address of the source.
    pub url: String,
    /// Name of the source.
    pub title: String,
    /// The passage, word for word.
    pub passage: String,
}

/// Sentences without a citation yet, each once.
pub fn uncited<'a>(script: &'a [String], citations: &[Citation]) -> Vec<&'a str> {
    let mut found: Vec<&str> = Vec::new();
    for sentence in script {
        if !found.contains(&sentence.as_str()) && !citations.iter().any(|c| c.sentence == *sentence) {
            found.push(sentence);
        }
    }
    found
}

/// Asks an agent which passages support the sentences that have no citation yet.
pub fn question(script: &[String], citations: &[Citation], sources: &[Source]) -> String {
    let number = |(i, text): (usize, &str)| format!("{}. {text}", i + 1);
    let sentences = uncited(script, citations).into_iter().enumerate().map(number).collect::<Vec<_>>().join("\n");
    let texts = sources.iter().enumerate().map(|(i, s)| format!("[{}] {}\n{}", i + 1, s.title, s.text));
    let texts = texts.collect::<Vec<_>>().join("\n\n");
    format!(
        r#"Attach sources to each sentence of a short video's narration.

THE WHOLE TEXT, to know who and what each sentence is about:
{}

SENTENCES TO ATTACH
{sentences}

SOURCES
{texts}

For each sentence:
- "is_fact": true if it states something checkable. Questions, greetings, feelings and the speaker's own guesses are false.
- "sources": at most 2 sources that say what the sentence says. "passage" is a passage COPIED WORD FOR WORD from that source in its original language, 8 to 40 words, enough for a reader to see the claim. If a source only says something similar, or covers half of the sentence, do not attach it. Every important thing, number and proper name in the sentence must be visible in the passages: if the sentence says four eggs stand for four drugs and the article only mentions four drugs, there is no source. With no source leave it empty, do not force it.
JSON: {{"sentence": [{{"i": 1, "is_fact": true, "sources": [{{"number": 3, "passage": "..."}}]}}]}}"#,
        script.join(" ")
    )
}

/// Only the words, so punctuation and letter case do not matter.
fn words(text: &str) -> String {
    let text = text.nfkc().collect::<String>().to_lowercase();
    NOT_WORDS.replace_all(&text, " ").trim().to_owned()
}

fn is_in(passage: &str, source: &Source) -> bool {
    let passage = words(passage);
    passage.chars().count() >= MIN_QUOTE && words(&source.text).contains(&passage)
}

/// The item that a number starting at 1 points to.
fn numbered<T>(items: &[T], number: &Value) -> Option<usize> {
    let place = usize::try_from(number.as_u64()?).ok()?.checked_sub(1)?;
    (place < items.len()).then_some(place)
}

/// Reads the answer to [`question`], drops every quote that is not in its source, and returns the
/// citations of the whole script in order.
pub fn read(script: &[String], citations: &[Citation], sources: &[Source], answer: &Value) -> Vec<Citation> {
    let asked = uncited(script, citations);
    let blank = |sentence: &&str| Citation { sentence: (*sentence).to_owned(), needs: false, sources: Vec::new() };
    let mut found: Vec<Citation> = asked.iter().map(blank).collect();
    for said in answer["sentence"].as_array().into_iter().flatten() {
        let Some(citation) = numbered(&asked, &said["i"]).map(|place| &mut found[place]) else { continue };
        citation.needs = said["is_fact"] == true;
        for quote in said["sources"].as_array().into_iter().flatten() {
            let Some(source) = numbered(sources, &quote["number"]).map(|place| &sources[place]) else { continue };
            let passage = quote["passage"].as_str().unwrap_or_default().trim();
            if is_in(passage, source) && !citation.sources.iter().any(|known| known.url == source.url) {
                let (url, title) = (source.url.clone(), source.title.clone());
                citation.sources.push(Quote { url, title, passage: cut(passage, MAX_QUOTE) });
            }
        }
        citation.sources.truncate(MAX_QUOTES);
        citation.needs |= !citation.sources.is_empty();
    }
    let mut ordered: Vec<Citation> = Vec::new();
    for sentence in script {
        if ordered.iter().any(|known| known.sentence == *sentence) {
            continue;
        }
        ordered.extend(found.iter().chain(citations).find(|c| c.sentence == *sentence).cloned());
    }
    ordered
}
