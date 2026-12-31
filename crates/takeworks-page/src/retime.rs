//! Moves what an agent placed at the time of a word, after the word got another time.

use std::sync::LazyLock;

use regex::{Captures, Regex};
use takeworks_video::Video;

use crate::{captions, looks, text::bare};

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)(<script[^>]*>)(.*?)(</script>)").unwrap());
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+\.\d+").unwrap());

/// Words shown large on `page` were placed at `old`, the times their words had before. Moves them to the times the
/// video has now. `None`: nothing has to move.
pub fn retime(page: &str, old: &[f64], video: &Video) -> Option<String> {
    let said = looks::spoken(video);
    let names: Vec<String> = said.iter().map(|word| bare(&word.text)).collect();
    let (mut moved, mut next) = (Vec::new(), 0);
    for shown in looks::key_words_on_page(video, page, "") {
        let shown: Vec<String> = shown.split_whitespace().map(bare).filter(|word| !word.is_empty()).collect();
        let Some(found) = names[next..].windows(shown.len()).position(|words| words == shown) else { continue };
        let first = next + found;
        next = first + shown.len();
        let times = old.iter().zip(&said).take(next).skip(first).map(|(&old, word)| (old, word.start));
        moved.extend(times.filter(|(old, new)| (new - old).abs() > 0.05 && *old > 0.5));
    }
    if moved.is_empty() {
        return None;
    }
    // captions have times of their own
    let (mut out, mut from) = (String::with_capacity(page.len()), 0);
    for block in captions::blocks(page) {
        out += &move_times(&page[from..block.start], &moved);
        out += &page[block.clone()];
        from = block.end;
    }
    Some(out + &move_times(&page[from..], &moved))
}

fn move_times(html: &str, moved: &[(f64, f64)]) -> String {
    let in_script = |script: &Captures| {
        if script[1].contains("src") {
            return script[0].to_owned();
        }
        let code = &script[2];
        let time = |number: &Captures| {
            let found = number.get_match();
            let (before, after) = (code[..found.start()].chars().next_back(), code[found.end()..].chars().next());
            let is_part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '.');
            let decimals = found.as_str().split_once('.').map_or(0, |(_, decimals)| decimals.len());
            let is_time =
                !before.is_some_and(|c| is_part(c) || c == '#') && !after.is_some_and(is_part) && decimals <= 3;
            let second: f64 = found.as_str().parse().unwrap_or(-1.0);
            // things start a little before their word
            let word = moved
                .iter()
                .filter(|(old, _)| is_time && old - second > -0.005 && old - second < 0.2)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            word.map_or_else(|| found.as_str().to_owned(), |(old, new)| short(second + new - old))
        };
        format!("{}{}{}", &script[1], NUMBER.replace_all(code, time), &script[3])
    };
    SCRIPT.replace_all(html, in_script).into_owned()
}

/// `3.50` is `3.5`, `3.00` is `3`.
fn short(second: f64) -> String {
    let text = format!("{second:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[cfg(test)]
mod tests {
    use takeworks_video::Sentence;

    use super::*;

    #[test]
    fn only_times_of_moved_words_change() {
        let sentence =
            Sentence { text: "Boil the water".into(), end: 4.0, words: vec![1.0, 2.6, 3.0], ..Sentence::default() };
        let video = Video { sentences: vec![sentence], ..Video::default() };
        let page = r##"<body><p>Water</p><script src="2.4.js">2.4</script><script>go("#a2.4",2.4,2.25,2.4.1,v2.4,2.4001,2.61,12.4)</script></body>"##;
        let moved = retime(page, &[1.0, 2.0, 2.4], &video).unwrap();
        assert!(
            moved.contains(
                r##"<script src="2.4.js">2.4</script><script>go("#a2.4",3,2.85,2.4.1,v2.4,2.4001,2.61,12.4)"##
            ),
            "{moved}"
        );
        assert_eq!(retime(page, &[1.0, 2.6, 3.0], &video), None);
    }
}
