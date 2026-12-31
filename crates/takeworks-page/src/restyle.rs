//! Gives a drawn page another caption style without an agent, and keeps what the user typed.

use std::sync::LazyLock;

use regex::Regex;
use takeworks_video::{Sentence, Video};

use crate::{
    Font,
    captions::{self, CAPTION, CaptionStyle, Markup},
    edits,
    text::{bare, px, round, unescape},
};

/// Fonts a page needs for captions the app puts on it, with the names they get in its folder `kit`.
pub const CAPTION_FONTS: [(Font, &str); 2] = [
    (("page", "BeVietnamPro-ExtraBold.ttf"), "tw-BeVietnamPro-ExtraBold.ttf"),
    (("fonts", "BeVietnamPro-Medium.ttf"), "tw-BeVietnamPro-Medium.ttf"),
];

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<script([^>]*)>(.*?)</script>").unwrap());
static SOURCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bsrc=").unwrap());
static MOVED_CAPTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.cap(?:[^\w(.-]|$)|ClassName\(\W*(?:clip )?cap\b").unwrap());
static CAPTION_CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"class="[^"]*\bcap\b"#).unwrap());
static CAPTION_RULE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(^|[^\w.])\.cap\b").unwrap());
static CAPTION_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"<div class="clip cap"[^>]*>(.*?)</div>"#).unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").unwrap());

/// Whether the captions of a page are plain elements that no script of the page moves.
fn has_simple_captions(page: &str) -> bool {
    let is_moved = SCRIPT
        .captures_iter(page)
        .filter(|script| !SOURCE.is_match(&script[1]))
        .any(|script| MOVED_CAPTION.is_match(&script[2]));
    let captions: Vec<&str> = CAPTION.find_iter(page).map(|caption| caption.as_str()).collect();
    !is_moved
        && !captions.is_empty()
        && captions.iter().all(|caption| caption.matches("<div").count() == 1)
        && CAPTION_CLASS.find_iter(page).count() == captions.len()
}

/// Swaps the captions of a page somebody else drew for a style of the app. What the user typed into captions moves into
/// the video. `None` when the page has no simple captions or no word has a time.
pub fn restyle(page: &str, video: &mut Video, style: CaptionStyle) -> Option<String> {
    let clean = captions::remove_style(&edits::remove(page));
    let has_times = !video.sentences.is_empty() && video.sentences.iter().all(|sentence| !sentence.words.is_empty());
    if !has_times || !has_simple_captions(&clean) {
        return None;
    }
    keep_typed_captions(page, video);
    let frame = video.frame();
    let (width, height) = (f64::from(frame.width), f64::from(frame.height));
    let (is_wide, tallness) = (width / height >= 1.2, height / width);
    let usual = if is_wide {
        54.0
    } else if tallness > 1.2 {
        66.0
    } else {
        56.0
    };
    let size = px(usual * (width / if is_wide { 1920.0 } else { 1080.0 }).sqrt());
    // the height is the one the agent keeps free for captions
    let (room, bottom) = match tallness {
        _ if is_wide => (px(width * 0.74), 0.066),
        tallness if tallness <= 1.6 => (800, 0.1),
        _ => (if video.has_safe_zone() { 760 } else { 850 }, 0.24),
    };
    #[allow(clippy::cast_precision_loss, reason = "sizes in px")]
    let (size_px, room_px) = (size as f64, room as f64);
    let letters = (room_px / (size_px * 0.54) * if is_wide { 1.0 } else { 1.7 }).floor() * style.density();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "length of a short text")]
    let letters = (letters as usize).max(8);
    let lines: Vec<_> = video.sentences.iter().flat_map(|sentence| captions::split(sentence, letters)).collect();
    let box_height = px(height * if is_wide { 0.34 } else { 0.21 });
    let elements = captions::elements(&lines, Markup::Styled { style, box_height }, video.duration);

    let css = format!(
        "@font-face{{font-family:TWC;font-weight:800;src:url(kit/tw-BeVietnamPro-ExtraBold.ttf)}}@font-face{{font-family:TWC;font-weight:500;src:url(kit/tw-BeVietnamPro-Medium.ttf)}}
.cap{{all:unset;position:absolute;z-index:60;left:{}px;width:{room}px;bottom:{}px;text-align:center;font-family:TWC;font-size:{size}px;line-height:1.24;font-weight:800;color:#fff;text-wrap:balance;text-shadow:0 2px 3px rgb(0 0 0/.75),0 0 22px rgb(0 0 0/.55)}}.cap .tw-words,.cap .tw-word{{all:unset}}.cap .o{{all:unset}}
{}",
        (px(width) - room).div_euclid(2),
        px(height * bottom),
        style.css(size_px, is_wide, width)
    );
    // stronger than what the page says about its own captions
    let css = CAPTION_RULE.replace_all(&css, "${1}body[data-tw-captions] .clip.cap");
    let new = captions::attach_style(&format!("<body>\n{}\n</body>", elements.join("\n")), Some(style), &css);
    captions::replace(&clean, &new)
}

fn count(text: &str) -> usize {
    text.split_whitespace().filter(|word| !bare(word).is_empty()).count()
}

/// Another style splits the sentences in other places, so words typed into a caption move into the sentence it belongs
/// to. Edits of how captions look are dropped: the new style decides that.
pub fn keep_typed_captions(page: &str, video: &mut Video) {
    let page = edits::remove(page);
    let shown: Vec<String> = CAPTION_TEXT
        .captures_iter(&page)
        .map(|caption| unescape(&TAG.replace_all(&caption[1], "")).trim().to_owned())
        .collect();
    let sentences = &mut video.sentences;
    video.manual_edits.retain(|edit| {
        if edit.id == "cap" {
            return false;
        }
        let place =
            edit.path.as_ref().and_then(|path| path.first()?.as_str()?.strip_prefix('C')?.parse::<usize>().ok());
        let Some(old) = place.and_then(|place| shown.get(place)).filter(|old| !old.is_empty()) else { return true };
        let new = edit.text.as_deref().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let is_known = edit.words.as_deref().is_some_and(|words| !words.is_empty() && old.starts_with(words));
        if new.is_empty() || !is_known {
            return true;
        }
        let sentence = sentences.iter_mut().find(|sentence| sentence.text.contains(old.as_str()));
        !sentence.is_some_and(|sentence| retype(sentence, old, &new))
    });
}

/// Puts `new` in the place of `old`. Other words than before share the same time. False: the times do not fit the text.
fn retype(sentence: &mut Sentence, old: &str, new: &str) -> bool {
    let Some((before, _)) = sentence.text.split_once(old) else { return false };
    let (first, old_count, new_count) = (count(before), count(old), count(new));
    let Some(&start) = sentence.words.get(first).filter(|_| new_count > 0 && first + old_count <= sentence.words.len())
    else {
        return false;
    };
    if old_count != new_count {
        let end = sentence.words.get(first + old_count).copied().unwrap_or(sentence.end);
        #[allow(clippy::cast_precision_loss, reason = "a number of words")]
        let time = |i: usize| round(start + (end - start) * i as f64 / new_count as f64, 2);
        sentence.words.splice(first..first + old_count, (0..new_count).map(time));
    }
    sentence.text = sentence.text.replacen(old, new, 1);
    true
}
