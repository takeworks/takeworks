//! Built-in caption styles. A caption template names one with `kind: <id>` in its header, and
//! `captions.js` moves it by the time of each word.

use std::sync::LazyLock;

use regex::Regex;
use takeworks_library::Template;
use takeworks_video::{Sentence, Video, json::spaced};

use crate::{
    Font, block,
    text::{bare, escape, px, round},
};

const SCRIPT: &str = include_str!("assets/captions.js");
const FOLLOW_TIMELINE: &str = "for(const l of Object.values(window.__timelines)){const f=l.eventCallback('onUpdate');l.eventCallback('onUpdate',()=>{if(f)f();WordCaptions.at(l.time())})}";

static BLOCK: LazyLock<Regex> = LazyLock::new(|| block::pattern("tw-cap"));
pub(crate) static CAPTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<div class="clip cap"[^>]*>.*?</div>\n?"#).unwrap());

/// A caption style the app draws itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionStyle {
    /// A box jumps from word to word.
    Jump,
    /// Words light up as they are said.
    Light,
    /// A tall stack of heavy words.
    Block,
    /// Handwritten words on scraps of paper.
    Paper,
    /// Quiet film subtitles.
    Film,
}

impl CaptionStyle {
    const ALL: [Self; 5] = [Self::Jump, Self::Light, Self::Block, Self::Paper, Self::Film];

    /// Its name in templates and in the page.
    pub fn id(self) -> &'static str {
        match self {
            Self::Jump => "jump",
            Self::Light => "light",
            Self::Block => "block",
            Self::Paper => "paper",
            Self::Film => "film",
        }
    }

    /// The style with this name.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.id() == id)
    }

    /// Characters in one caption, compared with plain captions.
    pub fn density(self) -> f64 {
        match self {
            Self::Jump => 0.82,
            Self::Light => 1.0,
            Self::Block => 0.3,
            Self::Paper => 0.72,
            Self::Film => 1.5,
        }
    }

    /// The style a template stands for, if it has one of these.
    pub fn of_template(slug: &str, captions: &str, templates: &[Template]) -> Option<Self> {
        if captions.is_empty() {
            return None;
        }
        Self::from_id(&templates.iter().find(|t| t.slug == slug)?.kind)
    }

    /// The style a video uses, `None` for plain captions.
    pub fn of_video(video: &Video, templates: &[Template]) -> Option<Self> {
        video.templates.iter().rev().find_map(|t| Self::of_template(&t.slug, &t.captions, templates))
    }

    /// Fonts to copy next to the page.
    pub fn fonts(self) -> &'static [Font] {
        match self {
            Self::Block => &[("fonts", "Phudu.ttf")],
            Self::Paper => &[("fonts", "PatrickHand-Regular.ttf")],
            _ => &[],
        }
    }

    /// Its CSS. `size` is the plain caption size in px, `width` the frame's.
    pub fn css(self, size: f64, is_wide: bool, width: f64) -> String {
        let r = |x: f64| px(size * x);
        match self {
            Self::Jump => format!(
                ".cap{{font-size:{}px;line-height:1.34}}.cap .tw-word{{display:inline-block;position:relative;z-index:1;padding:0 .16em;margin:0 -.1em}}.cap .tw-word.on{{color:#1B1A19;text-shadow:none}}.cap .o{{position:absolute;z-index:0;background:#F8B91A;border-radius:{}px;box-shadow:0 {}px {}px rgb(0 0 0/.35)}}.cap .tw-words{{position:static}}",
                r(1.12),
                r(0.24),
                r(0.06),
                r(0.3)
            ),
            Self::Light => format!(
                ".cap{{font-weight:500;font-size:{}px;line-height:1.36;letter-spacing:-.01em}}.cap .tw-word{{display:inline-block;padding-bottom:.06em;background:linear-gradient(#fff,#fff) 0 100%/0 .075em no-repeat}}",
                r(1.02)
            ),
            Self::Block => format!(
                "@font-face{{font-family:Phudu;font-weight:300 900;src:url(kit/Phudu.ttf)}}\n.cap{{text-align:left;font-family:Phudu;font-weight:900;text-transform:uppercase;line-height:1;text-shadow:0 .03em .2em rgb(0 0 0/.45)}}.cap .tw-words{{display:flex;flex-direction:column;align-items:flex-start;width:{}px}}.cap .tw-word{{white-space:nowrap}}.cap .tw-longest{{color:#F8B91A}}",
                px(width * if is_wide { 0.34 } else { 0.6 })
            ),
            Self::Paper => format!(
                "@font-face{{font-family:Tay;font-weight:400;src:url(kit/PatrickHand-Regular.ttf)}}\n.cap{{font-family:Tay;font-weight:400;font-size:{}px;line-height:1.22;text-shadow:none;color:#2A1E16}}.cap .tw-word{{display:inline-block;background:#F6EBD3;padding:.02em .26em .08em;margin:.07em -.03em;border-radius:3px;box-shadow:0 {}px {}px rgb(0 0 0/.4)}}",
                r(1.3),
                r(0.05),
                r(0.16)
            ),
            Self::Film => format!(
                ".cap{{font-weight:500;font-size:{}px;line-height:1.36;color:#F6E7A6;text-shadow:0 2px 3px rgb(0 0 0/.9),0 0 14px rgb(0 0 0/.5)}}",
                r(0.8)
            ),
        }
    }
}

/// A caption on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct Caption {
    /// Its words.
    pub text: String,
    /// When it comes on.
    pub start: f64,
    /// When it is fully said.
    pub end: f64,
    /// When each word is said.
    pub words: Vec<f64>,
}

/// How a caption is written into the page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Markup {
    /// Words only.
    Plain,
    /// With the time of each word, for a whole look.
    Timed,
    /// For a built-in style. `box_height` is the room a stack of words may take, in px.
    Styled {
        /// The style.
        style: CaptionStyle,
        /// Room for a stack of words, in px.
        box_height: i64,
    },
}

/// The elements for these captions. Each one stays until the next, at most `linger` seconds after
/// its last word, and the last one at most `last_linger`.
pub fn elements(captions: &[Caption], markup: Markup, duration: f64) -> Vec<String> {
    const LINGER: f64 = 0.5;
    const LAST_LINGER: f64 = 0.4;
    let end = |i: usize, caption: &Caption| match captions.get(i + 1) {
        Some(next) => next.start.min(caption.end + LINGER),
        None => duration.min(caption.end + LAST_LINGER),
    };
    captions.iter().enumerate().map(|(i, caption)| element(caption, end(i, caption), markup)).collect()
}

fn element(caption: &Caption, end: f64, markup: Markup) -> String {
    let words: Vec<f64> = caption.words.iter().map(|t| round(*t, 2)).collect();
    let mut data =
        format!("data-start=\"{:.2}\" data-duration=\"{:.2}\"", caption.start, (end - caption.start).max(0.2));
    if markup != Markup::Plain {
        data += &format!(" data-w=\"{}\"", spaced(&words).replace(' ', ""));
    }
    if let Markup::Styled { style: CaptionStyle::Block, box_height } = markup {
        data += &format!(" data-tw-height=\"{box_height}\"");
    }
    let class = if markup == Markup::Plain { "" } else { " class=tw-words" };
    let is_jump = matches!(markup, Markup::Styled { style: CaptionStyle::Jump, .. });
    let marker = if is_jump { "<i class=\"o\"></i>" } else { "" };
    format!("<div class=\"clip cap\" {data}><span{class}>{}</span>{marker}</div>", escape(&caption.text))
}

/// Splits a sentence into captions of about `max` characters, at punctuation first.
#[allow(clippy::cast_precision_loss, reason = "lengths of short texts")]
pub fn split(sentence: &Sentence, max: usize) -> Vec<Caption> {
    let max = max as f64;
    let length = |words: &[(&str, f64)]| words.iter().map(|(w, _)| w.chars().count() + 1).sum::<usize>() as f64;
    let mut times = sentence.words.iter();
    let mut time = sentence.start;
    let mut groups: Vec<Vec<(&str, f64)>> = vec![Vec::new()];
    for word in sentence.text.split_whitespace() {
        // a lone dash is not spoken, so it has no time of its own
        if !bare(word).is_empty() {
            time = times.next().copied().unwrap_or(time);
        }
        let Some(group) = groups.last_mut() else { break };
        group.push((word, time));
        let is_pause = word.ends_with(['.', '?', '!', ',', ';', ':', '…']);
        let so_far = length(group);
        if is_pause && so_far > max * 0.45 || so_far > max * 0.86 {
            groups.push(Vec::new());
        }
    }
    groups.retain(|group| !group.is_empty());
    // a short rest joins the caption before it
    if let [.., before, last] = &mut groups[..]
        && length(last) < max * 0.3
        && length(before) + length(last) < max * 1.25
    {
        before.append(last);
        groups.pop();
    }
    let ends: Vec<f64> = groups.iter().skip(1).map(|next| next[0].1).chain([sentence.end]).collect();
    let caption = |(group, end): (&Vec<(&str, f64)>, f64)| Caption {
        text: group.iter().map(|(word, _)| *word).collect::<Vec<_>>().join(" "),
        start: group[0].1,
        end,
        words: group.iter().map(|(_, time)| *time).collect(),
    };
    groups.iter().zip(ends).map(caption).collect()
}

/// Where the captions and the caption style of a page are, in order.
pub(crate) fn blocks(page: &str) -> Vec<std::ops::Range<usize>> {
    let mut all: Vec<_> = BLOCK.find_iter(page).chain(CAPTION.find_iter(page)).map(|found| found.range()).collect();
    all.sort_by_key(|block| block.start);
    // a style may hold the text of a caption
    let mut end = 0;
    all.retain(|block| {
        block.start >= end && {
            end = block.end;
            true
        }
    });
    all
}

/// The seconds at which the page shows captions of its own.
pub fn times(page: &str) -> Vec<(f64, f64)> {
    static START: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"data-start="([\d.]+)""#).unwrap());
    static LENGTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"data-duration="([\d.]+)""#).unwrap());
    let number = |of: &Regex, caption: &str| of.captures(caption)?.get(1)?.as_str().parse::<f64>().ok();
    let time = |caption: regex::Match| {
        let start = number(&START, caption.as_str())?;
        Some((start, start + number(&LENGTH, caption.as_str())?))
    };
    CAPTION.find_iter(page).filter_map(time).collect()
}

/// The page without its captions.
pub(crate) fn remove_elements(page: &str) -> String {
    CAPTION.replace_all(page, "").into_owned()
}

/// The page without a caption style.
pub fn remove_style(page: &str) -> String {
    BLOCK.replace_all(page, "").into_owned()
}

/// Puts a caption style in its own block, so it can be swapped without touching anything else.
/// `None` takes it off.
pub fn attach_style(page: &str, style: Option<CaptionStyle>, css: &str) -> String {
    let page = remove_style(page);
    let Some(style) = style else { return page };
    let block = format!(
        "\n<!--tw-cap--><style>{css}</style><script>document.body.dataset.twCaptions=\"{}\";{SCRIPT}\n{FOLLOW_TIMELINE}</script><!--/tw-cap-->",
        style.id()
    );
    block::insert_at_end(&page, &block)
}

/// Moves the captions and the caption style of `new` onto `page`. `None` when `page` has no place
/// for them, or moves its captions with its own code.
pub fn replace(page: &str, new: &str) -> Option<String> {
    let captions: Vec<&str> = CAPTION.find_iter(new).map(|m| m.as_str().trim_end_matches('\n')).collect();
    let place = CAPTION.find(page)?.start();
    if captions.is_empty() || remove_style(page).contains("WordCaptions=(") {
        return None;
    }
    let (before, after) = page.split_at(place);
    let page = format!("{before}{}\n{}", captions.join("\n"), remove_elements(after));
    let page = remove_style(&page);
    Some(match BLOCK.find(new) {
        Some(style) => block::insert_at_end(&page, style.as_str()),
        None => page,
    })
}
