//! Keeps videos from all coming out the same: length and story follow the template or the kind of
//! request, every video picks its own look, and the agent hears what the latest ones looked like.

use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::Value;
use takeworks_library::ChosenTemplate;
use takeworks_video::{Language, Video};

use crate::{Studio, templates::Kit};

const FONTS: &str = "Fonts in kit/, all with full Vietnamese: BeVietnamPro-ExtraBold.ttf and BeVietnamPro-Medium.ttf (modern sans), SpaceGrotesk.ttf (technical, weights 300 to 700), JetBrainsMono.ttf (code and commands, 100 to 800), Fraunces.ttf (bookish serif, 100 to 900), Anton.ttf (poster, very heavy and narrow), Phudu.ttf (old shop sign), PatrickHand-Regular.ttf (handwriting).";
/// Videos the agent hears about, out of the ones changed last.
const RECENT: usize = 5;
const LOOKED_AT: usize = 40;

fn pattern(text: &str) -> Regex {
    Regex::new(&format!("(?i){text}")).unwrap()
}

static SECONDS: LazyLock<fancy_regex::Regex> =
    LazyLock::new(|| fancy_regex::Regex::new(r"(?i)(?<![\d.,])(\d{1,3})[\s-]*(?:giây|seconds?|secs?|s)\b").unwrap());
static PROMO: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\bpromo\b|quảng cáo|quảng bá|giới thiệu (sản phẩm|app|ứng dụng|công cụ)|\bad for\b|advert|launch video")
});
static NO_3D: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\b(?:no|not|without|avoid|skip|never|don'?t|không|đừng|khỏi|bỏ|chẳng)\b[^.,;!?\n]{0,24}\b3-?d\b")
});
static ASKS_3D: LazyLock<fancy_regex::Regex> = LazyLock::new(|| {
    fancy_regex::Regex::new(r"(?i)#3d\b|\b3-?d (?:animations?|animated|style|look|models?|render\w*|scenes?|visuals?|graphics|videos?|cut-?aways?|solids?)\b|\b(?:use|using|with|make it|want|add) (?:real |some )?3-?d\b(?! print)|\b(?:dạng|kiểu|bằng|hình|dựng|làm|vẽ|cảnh|video|mô hình|phong cách|dùng) 3-?d\b|\bba chiều\b").unwrap()
});
/// English only: in Vietnamese "in 3D" means 3D printing.
static IN_3D: LazyLock<fancy_regex::Regex> =
    LazyLock::new(|| fancy_regex::Regex::new(r"(?i)\bin (?:real |full )?3-?d\b(?! print)").unwrap());
static LOOK_BLOCK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?s)<script[^>]*id="look"[^>]*>(.*?)</script>"#).unwrap());
static COLOUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#[0-9a-fA-F]{6}\b").unwrap());

/// The story template in use, as the library has it now, else as the video kept it.
pub(crate) struct StoryTemplate {
    pub name: String,
    pub story: String,
    clock: String,
    kind: String,
}

pub(crate) fn story_template(studio: &Studio, video: &Video) -> Option<StoryTemplate> {
    let chosen = video.templates.iter().rev().find(|t| !t.story.is_empty())?;
    Some(match studio.template(&chosen.slug) {
        Some(t) => StoryTemplate {
            name: t.name.clone(),
            story: t.story.clone(),
            clock: t.clock.clone(),
            kind: t.story_type.clone(),
        },
        None => StoryTemplate {
            name: chosen.name.clone(),
            story: chosen.story.clone(),
            clock: String::new(),
            kind: String::new(),
        },
    })
}

/// Seconds the user asked for, else the template's own length.
pub fn requested_seconds(studio: &Studio, video: &Video) -> Option<u64> {
    if let Some(asked) = takeworks_video::requested_seconds(&video.idea) {
        return Some(asked);
    }
    let usual: u64 = story_template(studio, video)?.clock.parse().ok()?;
    // with a template that has a length, any number of seconds in the idea is about the video
    let asked = SECONDS.captures(&video.idea).ok().flatten().and_then(|found| found.get(1)?.as_str().parse().ok());
    Some(asked.map_or(usual, |n: u64| n.clamp(5, 180)))
}

/// Whether this is a short advert, by its template or its request.
pub fn is_promo(studio: &Studio, video: &Video) -> bool {
    story_template(studio, video).is_some_and(|t| t.kind == "promo") || PROMO.is_match(&video.idea)
}

/// 3D is drawn only when asked for, in words or with a template made for it. A topic such as 3D
/// printers is not a request.
pub fn wants_3d(text: &str, templates: &[ChosenTemplate], app: Language) -> bool {
    if templates.iter().any(|t| t.look.to_lowercase().contains("3d")) {
        return true;
    }
    let asks = ASKS_3D.is_match(text).unwrap_or(false)
        || Language::for_video(text, app).is_english() && IN_3D.is_match(text).unwrap_or(false);
    asks && !NO_3D.is_match(text)
}

/// Whether an optional value holds something.
pub(crate) fn is_set(value: Option<&Value>) -> bool {
    !matches!(value, None | Some(Value::Null | Value::Bool(false))) && value != Some(&Value::String(String::new()))
}

/// The most used colours of a page.
fn colours(page: &str) -> String {
    const LOOKED_AT: usize = 200_000;
    const SHOWN: usize = 5;
    let start: String = page.chars().take(LOOKED_AT).collect();
    let mut counts: Vec<(String, usize)> = Vec::new();
    for found in COLOUR.find_iter(&start) {
        let colour = found.as_str().to_lowercase();
        match counts.iter_mut().find(|(known, _)| *known == colour) {
            Some((_, count)) => *count += 1,
            None => counts.push((colour, 1)),
        }
    }
    counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    counts.into_iter().take(SHOWN).map(|(colour, _)| colour).collect::<Vec<_>>().join(" ")
}

/// What a video looks like in one line. Newer pages say it themselves in a small JSON block, older
/// ones are described from the outside.
fn describe_look(studio: &Studio, video: &Video) -> Option<String> {
    let page = studio.videos.page(&video.id)?;
    let own: Option<Value> = LOOK_BLOCK.captures(&page).and_then(|found| serde_json::from_str(&found[1]).ok());
    if let Some(own) = own.as_ref().and_then(Value::as_object).filter(|own| !own.is_empty()) {
        let text = |value: &Value| match value {
            Value::String(text) => text.chars().take(140).collect::<String>(),
            other => other.to_string().chars().take(140).collect(),
        };
        return Some(own.iter().take(6).map(|(k, v)| format!("{k}: {}", text(v))).collect::<Vec<_>>().join("; "));
    }
    let colours = colours(&page);
    if colours.is_empty() {
        return None;
    }
    let is_solid = video.use_3d && page.to_lowercase().contains("three");
    let material = if is_solid { "3D solids" } else { "flat cartoon" };
    Some(format!("{material}; bold white captions with a dark outline, low in the frame; colours {colours}"))
}

fn recent_looks(studio: &Studio, video: &Video) -> Vec<String> {
    let mut found: Vec<(f64, String, String)> = studio
        .videos
        .latest(LOOKED_AT)
        .into_iter()
        .filter(|other| other.id != video.id && !other.is_cut)
        .filter_map(|other| Some((other.created, other.name.clone(), describe_look(studio, &other)?)))
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    found.into_iter().take(RECENT).map(|(_, name, look)| format!("- \"{name}\": {look}")).collect()
}

/// Asks for a look that suits this subject, before anything is drawn.
pub(crate) fn art(studio: &Studio, video: &Video) -> String {
    let is_fixed = video.templates.iter().any(|t| !t.look.is_empty())
        || !video.mentions.is_empty()
        || video.copied_from.is_some()
        || video.style.is_some();
    let recent = if is_fixed { Vec::new() } else { recent_looks(studio, video) };
    let recent = if recent.is_empty() {
        String::new()
    } else {
        format!(
            "\n- Their recent videos look like this. This one must CLEARLY differ in at least three of these, obvious from the thumbnail alone:\n{}",
            recent.join("\n")
        )
    };
    let solids = if video.use_3d { "3D solids, " } else { "" };
    let ways = if video.use_3d {
        "Cartoon characters and 3D solids are two ways among many, not the default.".to_owned()
    } else {
        let globe = if is_set(video.globe.as_ref()) {
            " The satellite globe in kit/ is the one exception: use it for the places."
        } else {
            ""
        };
        format!(
            "Cartoon characters are one way among many, not the default. Draw flat: no 3D models or three.js scenes, the person did not ask for them.{globe}"
        )
    };
    format!(
        r#"

This video's own look
- Before drawing, decide on a look that comes from the subject and its viewer: material (moving type, photos of the real interface, diagrams, cut paper, {solids}hand drawing, flat graphics...), palette, fonts, how captions appear, how scenes change. {ways} Software, numbers and opinions usually suit type and interface better than characters.
- {FONTS} Pick one or two that fit the voice of the video. Captions need not be white with a dark outline: a band, a shadow or coloured words on a flat ground are fine if they read clearly on every scene . When large words on screen already say the sentence, it needs no caption.
- Write your choice into index.html: <script type="application/json" id="look">{{"medium": "", "palette": "", "type": "", "captions": "", "motion": ""}}</script>, one short sentence each.{recent}"#
    )
}

/// The product's own page, photographed for a promo.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Site {
    url: String,
    shots: Vec<String>,
    background: Option<String>,
    colors: Option<Vec<String>>,
    fonts: Option<Vec<String>>,
    headings: Option<Vec<String>>,
    buttons: Option<Vec<String>>,
    logo: Option<Vec<f64>>,
}

fn site(studio: &Studio, video: &Video) -> Option<Site> {
    let file = studio.videos.web(&video.id).join("site/site.json");
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

/// What the real product looks like, when its page was photographed.
pub(crate) fn product(studio: &Studio, video: &Video) -> String {
    let Some(site) = site(studio, video) else { return String::new() };
    let list = |items: &Option<Vec<String>>, between: &str| items.as_deref().unwrap_or_default().join(between);
    let start = |text: String, max: usize| text.chars().take(max).collect::<String>();
    let shots: Vec<String> = site.shots.iter().map(|shot| format!("site/{shot}")).collect();
    let logo = match site.logo.as_deref() {
        Some([x, y, width, height, ..]) => format!(
            " The logo is in site/1.jpg at x={x:.0}, y={y:.0}, width {width:.0}, height {height:.0} (in 1280x800 units): crop exactly that."
        ),
        _ => String::new(),
    };
    format!(
        r"

THE REAL PRODUCT (the person named {url})
- Photos of the real page, 1280x800 or twice that: {shots}. Open every one before you plan. They are your source for the interface: crop to the exact part with an overflow:hidden box and enlarge until its words can be read, or rebuild a small piece of it so it can move, with the same labels and colours. Do not let a sticky menu show in the middle of a picture. This is the exception to the rule about outside images.
- Never invent an interface, label or number and present it as the product's. Where there is no picture, use type and shapes.
- Page colours: background {background}, {colours}. Page fonts: {fonts}. Use these colours for the video and the closest font you have.{logo}
- Words on the page: {headings}. Buttons: {buttons}",
        url = site.url,
        shots = shots.join(", "),
        background = site.background.as_deref().unwrap_or("None"),
        colours = list(&site.colors, " "),
        fonts = list(&site.fonts, ", "),
        headings = start(list(&site.headings, " | "), 900),
        buttons = start(list(&site.buttons, ", "), 200),
    )
}

/// Real pictures the launch kit can use. The kit lives on them, so with fewer than two the list is
/// empty and the agent draws on its own.
pub fn launch_pictures(studio: &Studio, video: &Video) -> Vec<String> {
    if Kit::for_look(studio, video) != Some(Kit::Launch) {
        return Vec::new();
    }
    let web = studio.videos.web(&video.id);
    let shots = site(studio, video).map(|site| site.shots).unwrap_or_default();
    let clips = video
        .footage
        .iter()
        .filter(|clip| clip.kind == takeworks_library::FootageKind::Image)
        .map(|clip| clip.clip.as_str());
    let mut files: Vec<String> = shots.iter().map(|shot| format!("site/{shot}")).collect();
    files.extend(video.pictures.iter().map(|picture| picture.file.clone()));
    files.extend(clips.map(|clip| format!("clips/{clip}.jpg")));
    files.retain(|file| web.join(file).is_file());
    if files.len() < 2 { Vec::new() } else { files }
}

pub(crate) fn launch_kit(studio: &Studio, video: &Video) -> String {
    let files = launch_pictures(studio, video);
    if files.is_empty() {
        return String::new();
    }
    format!(
        "\n\nREADY-MADE SCENES\nThere is a kit of moving scenes for this style. Read launch.md first and build the page with it; where it differs from the drawing instructions above, launch.md wins. Real pictures you can use: {}.",
        files.join(", ")
    )
}
