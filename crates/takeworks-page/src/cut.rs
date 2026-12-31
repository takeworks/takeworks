//! The page of a video cut from footage: the picture with titles, captions and a board as real text, so that all of it
//! can be changed by hand.

use std::{fmt::Write, sync::LazyLock};

use regex::{Captures, Regex};
use serde_json::Value;
use takeworks_video::{CutNarration, CutScene, Video};

use crate::{
    captions::{self, CaptionStyle, Markup},
    edits,
    looks::{self, Look},
    text::{escape, px},
};

const PAGE: &str = include_str!("assets/cut.html");
const FOOTAGE: &str = include_str!("assets/footage.js");
const FRAMES_PER_SECOND: f64 = 30.0;

static GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$\(([a-z_]+)\)").unwrap());
static CAPTION_PLACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"body\{--cap-y:(\d+)px").unwrap());
static PLACE_RULES: LazyLock<[Regex; 2]> =
    LazyLock::new(|| ["cap", "tw-source"].map(|name| Regex::new(&format!(r"(?m)^\.{name}\{{[^}}\n]*\}}$")).unwrap()));

/// A cut that is ready to be drawn.
#[derive(Debug, Clone, Copy)]
pub struct CutPage<'a> {
    /// The video.
    pub video: &'a Video,
    /// The first picture of every piece of footage.
    pub joins: &'a [usize],
    /// How its captions look. `None`: plain.
    pub captions: Option<CaptionStyle>,
    /// The look that replaces titles and captions.
    pub look: Option<Look>,
}

/// A page, and the key words to keep with the video.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnCut {
    /// The page.
    pub page: String,
    /// The words that a look shows large.
    pub key_words: Vec<String>,
}

/// Where things go, in px.
#[allow(clippy::struct_excessive_bools, reason = "each one is a shape of the frame")]
struct Layout {
    width: f64,
    height: f64,
    is_wide: bool,
    is_upright: bool,
    is_tall: bool,
    /// Words keep clear of the buttons of the video apps.
    is_safe: bool,
}

impl Layout {
    fn new(video: &Video) -> Self {
        let frame = video.frame();
        let (width, height) = (f64::from(frame.width), f64::from(frame.height));
        let (is_upright, is_tall) = (height / width > 1.2, height / width > 1.6);
        let is_wide = !is_upright && width / height >= 1.2;
        Self { width, height, is_wide, is_upright, is_tall, is_safe: is_tall && video.has_safe_zone() }
    }

    /// The text size of a plain caption.
    fn caption_size(&self, larger: f64) -> f64 {
        let usual = if self.is_wide {
            54.0
        } else if self.is_upright {
            66.0
        } else {
            56.0
        };
        px_f(usual * (self.width / if self.is_wide { 1920.0 } else { 1080.0 }).sqrt() * larger)
    }

    fn caption_width(&self) -> f64 {
        match self {
            Self { is_wide: true, width, .. } => px_f(width * 0.74),
            Self { is_safe: true, .. } => 760.0,
            Self { is_tall: true, .. } => 920.0,
            _ => 800.0,
        }
    }

    fn caption_bottom(&self) -> i64 {
        px(self.height
            * match self {
                Self { is_wide: true, .. } => 0.066,
                Self { is_safe: true, .. } => 0.24,
                Self { is_tall: true, .. } => 0.15,
                _ => 0.1,
            })
    }

    /// Letters in a plain caption: one row in a wide frame, about two in the others.
    fn letters(&self, width: f64, size: f64) -> f64 {
        (width / (size * 0.54) * if self.is_wide { 1.0 } else { 1.7 }).floor()
    }
}

fn px_f(value: f64) -> f64 {
    value.round_ties_even()
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "lengths of short texts")]
fn letters_of(plain: f64, style: Option<CaptionStyle>) -> usize {
    ((plain * style.map_or(1.0, CaptionStyle::density)) as usize).max(8)
}

/// How much larger the captions are than usual.
fn caption_scale(narration: &CutNarration) -> f64 {
    narration.other.get("caption_size").and_then(Value::as_f64).unwrap_or(1.0)
}

fn fill(template: &str, values: &[(&str, String)]) -> String {
    let value =
        |gap: &Captures| values.iter().find(|(name, _)| *name == &gap[1]).map_or("", |(_, value)| value).to_owned();
    GAP.replace_all(template, value).into_owned()
}

/// A scene from its first to its last second.
struct Span<'a> {
    scene: &'a CutScene,
    start: f64,
    end: f64,
}

fn spans<'a>(video: &Video, narration: &'a CutNarration) -> Vec<Span<'a>> {
    if video.is_beat {
        return narration
            .scenes
            .iter()
            .enumerate()
            .map(|(i, scene)| {
                let start = scene.other.get("start").and_then(Value::as_f64).unwrap_or(0.0);
                let end = scene.other.get("end").and_then(Value::as_f64).unwrap_or(video.duration);
                let start = if i == 0 { 0.0 } else { crate::text::round(start, 3) };
                Span { scene, start, end: crate::text::round(end.max(start + 0.05), 3) }
            })
            .collect();
    }
    let (mut spans, mut next): (Vec<Span>, _) = (Vec::new(), 0);
    for (i, scene) in narration.scenes.iter().enumerate() {
        let first = video.sentences.get(next).map_or(video.duration, |sentence| sentence.start);
        let start = if i == 0 { 0.0 } else { (first - 0.12).max(0.0) };
        if let Some(before) = spans.last_mut() {
            before.end = crate::text::round(start, 3);
        }
        spans.push(Span { scene, start, end: video.duration });
        next += scene.sentence.len();
    }
    spans
}

impl CutPage<'_> {
    /// The whole page.
    pub fn draw(&self) -> DrawnCut {
        let narration = self.video.narration.clone().unwrap_or_default();
        let layout = Layout::new(self.video);
        let scale = caption_scale(&narration);
        let size = layout.caption_size(scale);
        let width = layout.caption_width();
        let plain = layout.letters(width, size);
        let style = self.captions.filter(|_| narration.show_captions && self.look.is_none());

        let (mut elements, mut moves) = self.scenes(&narration, &layout);
        if narration.show_captions {
            let lines: Vec<_> =
                self.video.sentences.iter().flat_map(|s| captions::split(s, letters_of(plain, style))).collect();
            // over footage a stack of words stays low enough to leave the face free
            let box_height = px(layout.height * if layout.is_wide { 0.34 } else { 0.11 } * scale);
            let markup = style.map_or(Markup::Plain, |style| Markup::Styled { style, box_height });
            elements.extend(captions::elements(&lines, markup, self.video.duration));
        }
        moves.extend(self.moves_of_the_picture(&layout));
        let page = self.fill_page(&layout, size, &elements, &moves);
        match self.look {
            None => {
                let css = style.map(|style| style.css(size, layout.is_wide, layout.width)).unwrap_or_default();
                DrawnCut { page: captions::attach_style(&page, style, &css), key_words: narration.key_words }
            }
            Some(look) => {
                let key_words = looks::key_words(self.video, &narration, "");
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "length of a short text")]
                let page = looks::draw(look, self.video, &narration, &key_words, &page, plain as usize);
                DrawnCut { page, key_words }
            }
        }
    }

    /// Moves the captions of a new drawing onto `page`, and keeps everything else on it, such as what an agent drew.
    /// `None` when that cannot be done.
    pub fn draw_captions_on(&self, page: &str) -> Option<String> {
        let new = self.draw().page;
        captions::replace(&edits::remove(page), &new).map(|page| in_same_place(page, &new))
    }

    /// Titles, numbers and the board at the end, and how they move.
    fn scenes(&self, narration: &CutNarration, layout: &Layout) -> (Vec<String>, Vec<String>) {
        let (mut elements, mut moves) = (Vec::new(), Vec::new());
        let spans = spans(self.video, narration);
        for (i, Span { scene, start, end }) in spans.iter().enumerate() {
            let has_board = i + 1 == spans.len() && !narration.stuck.is_empty();
            let mut inside = String::new();
            let has_title = !scene.subheading.is_empty() || scene.number != 0;
            // the board needs the place of the title, except in a wide frame
            if has_title && (!has_board || layout.is_wide) {
                let _ = write!(inside, r#"<div class="subheading" id="t{i}">"#);
                if scene.number != 0 {
                    let _ = write!(inside, r#"<b class="tw-number">{}</b>"#, scene.number);
                }
                if !scene.subheading.is_empty() {
                    let _ = write!(inside, r#"<span class="tw-title">{}</span>"#, escape(&scene.subheading));
                }
                inside += "</div>";
                let mut come = format!(
                    r##"tl.from("#t{i}",{{x:-60,opacity:0,duration:.5,ease:"power3.out"}},{:.3});"##,
                    start + 0.1
                );
                if layout.is_wide && end - start > 6.0 {
                    let _ = write!(
                        come,
                        r##"tl.to("#t{i}",{{scale:.68,duration:.6,ease:"power2.inOut"}},{:.3});"##,
                        start + 3.4
                    );
                }
                moves.push(come);
            }
            if has_board {
                inside += &board(narration);
                moves.push(self.moves_of_the_board(*start, layout));
            }
            elements.push(format!(
                r#"<div class="clip" data-start="{start:.3}" data-duration="{:.3}" data-label="{}">{inside}</div>"#,
                end - start,
                escape(&scene.name)
            ));
        }
        (elements, moves)
    }

    fn moves_of_the_board(&self, start: f64, layout: &Layout) -> String {
        let said: Vec<f64> = self
            .video
            .other
            .get("end_mark")
            .and_then(|said| serde_json::from_value(said.clone()).ok())
            .unwrap_or_default();
        let first = said.iter().copied().reduce(f64::min).unwrap_or(start);
        let appears = (first - 0.4).max(start + 0.1);
        let mut moves = String::new();
        if layout.is_wide {
            let _ = write!(
                moves,
                r##"tl.to("#tw-frame",{{scale:.63,x:70,y:{},borderRadius:28,duration:.6,ease:"power3.inOut"}},{start:.3});"##,
                px(layout.height * 0.145)
            );
        }
        let _ =
            write!(moves, r##"tl.from("#tw-board",{{opacity:0,y:30,duration:.45,ease:"power3.out"}},{appears:.3});"##);
        for (i, second) in said.iter().enumerate() {
            let _ = write!(
                moves,
                r##"tl.from("#k{i}",{{opacity:0,x:-24,duration:.4,ease:"power3.out"}},{:.3});"##,
                second.max(appears + 0.15)
            );
        }
        moves
    }

    fn moves_of_the_picture(&self, layout: &Layout) -> Vec<String> {
        let mut moves = Vec::new();
        // with two people stacked, captions sit on the seam between them and nobody is darkened. These are variables on
        // the body, so that another caption style keeps the place
        let mut were_two = false;
        for &(from, _, people) in &self.video.segments {
            let are_two = people == 2;
            if are_two != were_two {
                were_two = are_two;
                let place = if are_two { px((layout.height / 2.0).floor()) } else { layout.caption_bottom() };
                let (up, shade) = if are_two { (50, 0) } else { (0, 1) };
                let second = from / FRAMES_PER_SECOND;
                moves.push(format!(
                    r#"tl.set("body",{{"--cap-y":"{place}px","--cap-up":"{up}%"}},{second:.3});tl.set(".tw-shade",{{opacity:{shade}}},{second:.3});"#
                ));
            }
        }
        if self.video.is_beat {
            return moves;
        }
        // a small zoom at every join hides the jump between two moments of the same shot
        for (i, &join) in self.joins.iter().enumerate() {
            let scale = if i % 2 == 0 { "1" } else { "1.04" };
            #[allow(clippy::cast_precision_loss, reason = "a number of pictures")]
            let second = join as f64 / FRAMES_PER_SECOND;
            moves.push(format!(r##"tl.set("#tw-footage",{{scale:{scale}}},{second:.3});"##));
        }
        moves
    }

    fn fill_page(&self, layout: &Layout, size: f64, elements: &[String], moves: &[String]) -> String {
        let Layout { width, height, is_wide, .. } = *layout;
        let either = |wide: i64, other: i64| if is_wide { wide } else { other }.to_string();
        let left = if is_wide { 70 } else { 60 };
        let top = match layout {
            Layout { is_wide: true, .. } => 54,
            Layout { is_upright: false, .. } => 40,
            Layout { is_safe: true, .. } => 218,
            _ => 120,
        };
        let buttons = if layout.is_upright && (layout.is_safe || !layout.is_tall) { 100 } else { 0 };
        let title_width = if is_wide { px(width * 0.62) } else { px(width) - 2 * left - buttons };
        let board_place = if is_wide {
            format!(
                "left:{}px;right:{left}px;top:{}px;height:{}px;align-content:center",
                px(width * 0.63) + left + 40,
                px(height * 0.145),
                px(height * 0.63)
            )
        } else {
            format!("left:{left}px;right:{}px;top:{top}px", left + buttons)
        };
        let origin = self.video.origin.clone().unwrap_or_default();
        let source = if self.video.language().is_english() { "Source" } else { "Nguồn" };
        let spoken = origin.language.filter(|language| !language.is_empty()).unwrap_or_else(|| "vi".into());
        let caption_width = px(layout.caption_width());
        let bottom = layout.caption_bottom();
        let page = fill(
            PAGE,
            &[
                ("language", escape(&spoken)),
                ("title", escape(&self.video.name)),
                ("caption_bottom", bottom.to_string()),
                ("width", px(width).to_string()),
                ("height", px(height).to_string()),
                ("shade", px(height * if is_wide { 0.34 } else { 0.5 }).to_string()),
                ("left", left.to_string()),
                ("top", top.to_string()),
                ("title_width", title_width.to_string()),
                ("title_gap", either(22, 24)),
                ("number_box", either(96, 120)),
                ("number_size", either(62, 78)),
                ("title_size", either(54, 62)),
                ("board_place", board_place),
                ("board_gap", either(20, 10)),
                ("line_color", if is_wide { "#262422" } else { "rgb(20 19 18/.86)" }.into()),
                ("line_padding", if is_wide { "22px 24px" } else { "11px 22px 13px" }.into()),
                ("line_size", either(38, 34)),
                ("caption_left", (px(width) - caption_width).div_euclid(2).to_string()),
                ("caption_width", caption_width.to_string()),
                ("caption_size", px(size).to_string()),
                ("source_bottom", if is_wide { 22 } else { (bottom - 56).max(22) }.to_string()),
                ("source_size", either(22, 26)),
                ("elements", elements.join("\n")),
                ("duration", format!("{:?}", self.video.duration)),
                ("source", format!("{source}: {}", escape(&origin.channel))),
                ("footage", FOOTAGE.into()),
                ("moves", moves.join("\n")),
                ("last_moment", format!("{:.3}", self.video.duration - 0.001)),
            ],
        );
        if !self.video.is_beat {
            return page;
        }
        // For a beat montage, show one centered end-credits line (footage + music) over the closing 2.6 seconds.
        let credits = self
            .video
            .other
            .get("beat_credits")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
            .map(escape)
            .unwrap_or_else(|| format!("{source}: {}", escape(&origin.channel)));
        let end_dur = 2.6_f64.min(self.video.duration);
        let end_start = (self.video.duration - end_dur).max(0.0);
        let old_src = format!(
            r#"<div class="clip tw-source" data-start="0" data-duration="{:?}">{source}: {}</div>"#,
            self.video.duration,
            escape(&origin.channel)
        );
        let new_src = format!(
            r#"<div class="clip tw-source" data-start="{end_start:.3}" data-duration="{end_dur:.3}" style="left:48px;right:48px;text-align:center">{credits}</div>"#
        );
        page.replace(&old_src, &new_src)
    }
}

fn board(narration: &CutNarration) -> String {
    let line = |(i, line): (usize, &Value)| {
        let wording = escape(line["wording"].as_str().unwrap_or_default());
        format!(r#"<div class="tw-line" id="k{i}"><b>{}</b><span>{wording}</span></div>"#, i + 1)
    };
    let lines: String = narration.stuck.iter().enumerate().map(line).collect();
    format!(r#"<div class="tw-board" id="tw-board">{lines}</div>"#)
}

/// Gives the captions and the source line of `page` the place they have on `new`. Older pages may still keep clear of
/// the buttons of the video apps.
fn in_same_place(mut page: String, new: &str) -> String {
    let place = |page: &str| CAPTION_PLACE.captures(page).map(|found| found[1].to_owned());
    if let (Some(old), Some(new)) = (place(&page), place(new)) {
        page = page.replace(&format!("--cap-y:{old}px"), &format!("--cap-y:{new}px"));
        page = page.replace(&format!(r#""--cap-y":"{old}px""#), &format!(r#""--cap-y":"{new}px""#));
    }
    for rule in &*PLACE_RULES {
        if let Some(rule_there) = rule.find(new) {
            page = rule.replace(&page, regex::NoExpand(rule_there.as_str())).into_owned();
        }
    }
    page
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use takeworks_video::Sentence;

    use super::*;

    #[test]
    fn beat_montage_page_has_voice_captions_and_end_credits_only() {
        let mut ch1_other = serde_json::Map::new();
        ch1_other.insert("start".into(), json!(0.0));
        ch1_other.insert("end".into(), json!(12.0));
        let mut ch2_other = serde_json::Map::new();
        ch2_other.insert("start".into(), json!(12.0));
        ch2_other.insert("end".into(), json!(35.0));
        let mut video = Video {
            name: "Apollo 11".into(),
            is_beat: true,
            duration: 35.0,
            sentences: vec![Sentence {
                text: "The Eagle has landed".into(),
                start: 28.0,
                end: 30.8,
                words: vec![28.0, 28.4, 29.0, 29.8],
                ..Sentence::default()
            }],
            narration: Some(CutNarration {
                scenes: vec![
                    CutScene { name: "Liftoff".into(), other: ch1_other, ..CutScene::default() },
                    CutScene { name: "Landing".into(), other: ch2_other, ..CutScene::default() },
                ],
                show_captions: true,
                ..CutNarration::default()
            }),
            ..Video::default()
        };
        video.other.insert("beat_credits".into(), json!("Footage: NASA  ·  Music: EyesInTheVoid"));
        let page = CutPage { video: &video, joins: &[0, 30, 60], captions: None, look: None }.draw().page;
        assert!(page.contains("The Eagle has landed"));
        assert!(page.contains("Footage: NASA  ·  Music: EyesInTheVoid"));
        assert!(page.contains(r#"class="clip tw-source" data-start="32.400" data-duration="2.600""#), "{page}");
        assert!(!page.contains("scale:1.04"), "beat cuts should not add alternating jump-cut zoom");
    }
}
