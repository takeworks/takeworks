//! What is said, and which of it is worth showing large.

use std::sync::LazyLock;

use regex::Regex;
use scraper::{ElementRef, Html, Node};
use takeworks_video::{CutNarration, Video};

use super::events::titles;
use crate::{captions, edits, text::bare};

const MAX_FROM_PAGE: usize = 12;
/// Seconds between key words the app picks.
const PICK_GAP: f64 = 3.0;

/// Words too common to be a key word.
const COMMON: &str = "about after again because been before being could does doing don't down every from have here into just like more most much never only other over really said same should some such than that that's their them then there these they thing things think this those through very want was well were what when where which while will with would your you're a the and or but của và là những được không cho với một người trong này khi các để thì mà cũng như rồi phải làm nói vậy nhiều chúng chiếc phiên khoảng cũng luôn thôi nhất nên đang đến trên dưới trước theo bằng hoặc nhưng nếu còn mình bạn tôi anh chị em nó thật rất hơn vẫn từng mỗi mọi đây đó kia sao vì bởi chính bản kiểu loại giờ máy";

static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d\d").unwrap());

/// A word and when it is said.
#[derive(Debug, Clone, PartialEq)]
pub struct SpokenWord {
    /// As written, punctuation included.
    pub text: String,
    /// When it starts.
    pub start: f64,
    /// When the next one starts, or the sentence ends.
    pub end: f64,
}

/// Every spoken word of a video.
pub fn spoken(video: &Video) -> Vec<SpokenWord> {
    let mut out = Vec::new();
    for sentence in &video.sentences {
        let words: Vec<&str> = sentence.text.split_whitespace().filter(|word| !bare(word).is_empty()).collect();
        let time = |i: usize| sentence.words.get(i).copied().unwrap_or(sentence.end);
        for (i, word) in words.iter().enumerate() {
            let end = if i + 1 < words.len() { time(i + 1) } else { sentence.end };
            out.push(SpokenWord { text: (*word).to_owned(), start: time(i), end });
        }
    }
    out
}

/// Text in the blocks of a page, inner blocks first. Text of an inner block does not count for the
/// outer one.
fn block_texts(page: &str) -> Vec<String> {
    const BLOCKS: [&str; 7] = ["div", "p", "h1", "h2", "script", "style", "title"];
    const NOT_SHOWN: [&str; 3] = ["script", "style", "title"];
    const NOT_KEY_WORDS: [&str; 5] = ["cap", "tw-source", "subheading", "tw-board", "tw-line"];

    fn own_text(element: ElementRef, blocks: &[&str], out: &mut String) {
        for child in element.children() {
            if let Node::Text(text) = child.value() {
                out.push_str(text);
            } else if let Some(child) = ElementRef::wrap(child).filter(|c| !blocks.contains(&c.value().name())) {
                own_text(child, blocks, out);
            }
        }
    }
    fn visit(element: ElementRef, out: &mut Vec<String>) {
        element.children().filter_map(ElementRef::wrap).for_each(|child| visit(child, out));
        let name = element.value().name();
        if !BLOCKS.contains(&name)
            || NOT_SHOWN.contains(&name)
            || element.value().classes().any(|class| NOT_KEY_WORDS.contains(&class))
        {
            return;
        }
        let mut text = String::new();
        own_text(element, &BLOCKS, &mut text);
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            out.push(text);
        }
    }
    let mut out = Vec::new();
    visit(Html::parse_document(page).root_element(), &mut out);
    out
}

fn bare_words(text: &str) -> Vec<String> {
    text.split_whitespace().map(bare).filter(|word| !word.is_empty()).collect()
}

/// Key words an agent already made pop on this page, so a look shows the same ones: short texts
/// that are also said, and are not part of the title.
pub fn key_words_on_page(video: &Video, page: &str, title: &str) -> Vec<String> {
    let page = captions::remove_style(&edits::remove(page));
    let said: Vec<String> = spoken(video).iter().map(|word| bare(&word.text)).collect();
    let title = bare_words(title).concat();
    let is_key = |text: &String| {
        let words = bare_words(text);
        (1..=4).contains(&words.len())
            && !title.contains(&words.concat())
            && said.windows(words.len()).any(|w| w == words)
    };
    block_texts(&page).into_iter().filter(is_key).take(MAX_FROM_PAGE).collect()
}

/// The longest uncommon word of each stretch of speech.
fn pick(video: &Video) -> Vec<String> {
    let mut words = spoken(video);
    words.retain(|word| {
        let plain = word.text.to_lowercase();
        let plain = plain.trim_matches(['.', ',', '!', '?', ';', ':']);
        (bare(&word.text).chars().count() >= 5 || NUMBER.is_match(&word.text)) && !COMMON.split(' ').any(|c| c == plain)
    });
    words.sort_by_key(|word| std::cmp::Reverse(bare(&word.text).chars().count()));
    let mut picked: Vec<SpokenWord> = Vec::new();
    for word in words {
        if picked.iter().all(|p| bare(&p.text) != bare(&word.text) && (word.start - p.start).abs() >= PICK_GAP) {
            picked.push(word);
        }
    }
    picked.sort_by(|a, b| a.start.total_cmp(&b.start).then_with(|| a.text.cmp(&b.text)));
    let trimmed = |word: &SpokenWord| word.text.trim_matches(|c: char| !c.is_alphanumeric() && c != '_').to_owned();
    picked.iter().map(trimmed).collect()
}

/// The key words of a cut video: the ones chosen with its lines, else the ones an agent put on the
/// page, else picked here. The caller keeps them with the video.
pub fn key_words(video: &Video, narration: &CutNarration, page: &str) -> Vec<String> {
    if !narration.key_words.is_empty() {
        return narration.key_words.clone();
    }
    let title = titles(video, narration).into_iter().next().map(|title| title.text).unwrap_or_default();
    let found = key_words_on_page(video, page, &title);
    if found.is_empty() { pick(video) } else { found }
}
