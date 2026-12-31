//! Changes the user made by hand on the picture. The list is in the video's file, and copied as one
//! block into the page, so the preview, the checker and the camera all show it.

use std::{collections::BTreeMap, io, path::Path, sync::LazyLock};

use regex::Regex;
use serde::Serialize;
use serde_json::{Number, Value, json};
use takeworks_timeline::Key;
use takeworks_video::{Edit, EditStyle, PartColour};
use unicode_normalization::UnicodeNormalization;

use crate::{Font, block, copy_fonts, text::round};

const SCRIPT: &str = include_str!("assets/edits.js");
/// Fonts a computer may have.
const FONTS: [&str; 5] = [
    "'Avenir Next',sans-serif",
    "Georgia,serif",
    "'Helvetica Neue',sans-serif",
    "ui-rounded,sans-serif",
    "Menlo,monospace",
];
/// The fonts of the app, by the name an edit has for them. They look the same on every computer. The page script knows the
/// same ones.
const OWN_FONTS: [(&str, Font); 8] = [
    ("TW BeVietnam", ("page", "BeVietnamPro-ExtraBold.ttf")),
    ("TW BeVietnam Medium", ("page", "BeVietnamPro-Medium.ttf")),
    ("TW Anton", ("page", "Anton.ttf")),
    ("TW Phudu", ("page", "Phudu.ttf")),
    ("TW Fraunces", ("page", "Fraunces.ttf")),
    ("TW SpaceGrotesk", ("page", "SpaceGrotesk.ttf")),
    ("TW PatrickHand", ("page", "PatrickHand-Regular.ttf")),
    ("TW JetBrainsMono", ("page", "JetBrainsMono.ttf")),
];
const MAX_EDITS: usize = 200;
/// Edits listed for the agent.
const MAX_DESCRIBED: usize = 40;
/// Edits every caption at once.
const ALL_CAPTIONS: &str = "cap";

static BLOCK: LazyLock<Regex> = LazyLock::new(|| block::pattern("tw-edits"));
static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:cap|m[a-z0-9]{1,16})$").unwrap());
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[A-Za-z][\w-]{0,30}$").unwrap());
static COLOUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}$").unwrap());

/// Also one that lets something through.
static PART_COLOUR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#[0-9a-fA-F]{6}(?:[0-9a-fA-F]{2})?$").unwrap());
static PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:\d{1,4}(?:/\d{1,4}){0,30})?$").unwrap());
const MAX_PART_COLOURS: usize = 24;
const MAX_PARTS: usize = 80;

/// The values that can change over time, with the least and the most each can be.
const MOVES: [(&str, f64, f64); 5] =
    [("x", -4000.0, 4000.0), ("y", -4000.0, 4000.0), ("s", 0.05, 8.0), ("r", -360.0, 360.0), ("o", 0.0, 1.0)];
/// Points of one value.
const MAX_KEYS: usize = 300;
/// The last picture a point can be at, an hour into a scene.
const LAST_PICTURE: i64 = 60 * 60 * 30;

/// The list of edits cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("These edits could not be read")]
pub struct BadEdits;

/// The page without the edits.
pub fn remove(page: &str) -> String {
    BLOCK.replace_all(page, "").into_owned()
}

/// The page with exactly these edits. With `always`, the block is there even without edits, which
/// the editor needs.
pub fn attach<E: Serialize>(page: &str, edits: &[E], always: bool) -> String {
    let page = remove(page);
    if edits.is_empty() && !always {
        return page;
    }
    // text the user typed must not be able to close the script it sits in
    let list = serde_json::to_string(edits).unwrap_or_else(|_| "[]".to_owned());
    let list = list.replace('<', "\\u003c").replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029");
    let block = format!(
        "\n<!--tw-edits--><script type=\"application/json\" id=\"tw-edits\">{list}</script><script>{SCRIPT}</script><!--/tw-edits-->"
    );
    block::insert_at_end(&page, &block)
}

/// Puts the fonts of the app that these edits use next to the page. `assets` is the folder with `page`.
pub fn add_fonts(edits: &[Edit], assets: &Path, kit: &Path) -> io::Result<()> {
    let is_used = |name: &str| edits.iter().any(|edit| edit.font.as_deref() == Some(name));
    let missing = OWN_FONTS.iter().filter(|(name, (_, file))| is_used(name) && !kit.join(file).is_file());
    let missing: Vec<Font> = missing.map(|(_, font)| *font).collect();
    if missing.is_empty() { Ok(()) } else { copy_fonts(&missing, assets, kit) }
}

/// What a window sent, together with what somebody else changed after `base`, the list it started from. Of a thing that
/// both changed the one that is sent counts. Without `base` the sent list is all there is.
pub fn join(sent: &Value, base: &Value, there: &Value) -> Value {
    let (Some(list), Some(base), Some(there)) = (sent.as_array(), base.as_array(), there.as_array()) else {
        return sent.clone();
    };
    let find = |list: &[Value], id: &Value| list.iter().find(|edit| edit["i"] == *id).cloned();
    let mut all = Vec::new();
    for edit in list {
        let id = &edit["i"];
        if find(base, id).as_ref() == Some(edit) {
            // this window did not touch it. Somebody else may have, or taken it away
            all.extend(find(there, id));
        } else {
            all.push(edit.clone());
        }
    }
    let is_new = |edit: &&Value| find(base, &edit["i"]).is_none() && find(list, &edit["i"]).is_none();
    all.extend(there.iter().filter(is_new).cloned());
    all.into()
}

/// Keeps only known fields within their limits. The list goes straight into the page, so no other
/// CSS and no path gets through. `pictures` are the files an edit may switch to.
pub fn check(sent: &Value, pictures: &[String]) -> Result<Vec<Edit>, BadEdits> {
    let sent = sent.as_array().filter(|list| list.len() <= MAX_EDITS).ok_or(BadEdits)?;
    let mut kept: Vec<Edit> = Vec::new();
    for item in sent {
        let edit = check_one(item, pictures)?;
        if !changes_something(&edit) {
            continue;
        }
        match kept.iter_mut().find(|old| old.id == edit.id) {
            Some(old) => *old = edit,
            None => kept.push(edit),
        }
    }
    Ok(kept)
}

fn check_one(item: &Value, pictures: &[String]) -> Result<Edit, BadEdits> {
    let text = |key: &str| item[key].as_str().unwrap_or_default();
    let start = |key: &str, max: usize| text(key).chars().take(max).collect::<String>();
    let id = text("i");
    if !ID.is_match(id) {
        return Err(BadEdits);
    }
    let kind = Some(text("k")).filter(|k| matches!(*k, "text" | "picture" | "visuals" | "captions"));
    let mut edit = Edit {
        id: id.to_owned(),
        kind: kind.unwrap_or("visuals").to_owned(),
        label: start("label", 60),
        ..Edit::default()
    };
    if id != ALL_CAPTIONS {
        edit.path = Some(check_path(&item["p"])?);
        edit.tag = Some(text("g")).filter(|tag| TAG.is_match(tag)).map(str::to_owned);
        if edit.tag.is_none() {
            return Err(BadEdits);
        }
        edit.class = Some(start("l", 200));
        edit.words = Some(start("d", 60));
        if matches!(edit.kind.as_str(), "text" | "captions") {
            edit.text = item["t"].as_str().map(|t| t.nfc().take(400).collect());
        }
    }
    let number = |key: &str, min: f64, max: f64| limited(item[key].as_number()?, min, max);
    let [x, y, scale, rotation, opacity] = MOVES.map(|(key, min, max)| number(key, min, max));
    (edit.x, edit.y, edit.scale, edit.rotation) = (x, y, scale, rotation);
    if id != ALL_CAPTIONS {
        edit.opacity = opacity;
        edit.keys = check_keys(&item["keys"]);
    }
    edit.radius = number("b", 0.0, 1000.0);
    let one_of = |key: &str, known: &dyn Fn(&str) -> bool| Some(text(key)).filter(|x| known(x)).map(str::to_owned);
    edit.colour = one_of("m", &|x| COLOUR.is_match(x));
    edit.part_colours = (id != ALL_CAPTIONS).then(|| check_parts(&item["cs"])).flatten();
    edit.font = one_of("f", &|x| FONTS.contains(&x) || OWN_FONTS.iter().any(|(name, _)| *name == x));
    edit.align = one_of("a", &|x| matches!(x, "left" | "center" | "right"));
    edit.picture = one_of("u", &|x| pictures.iter().any(|p| p == x));
    let switch = |key: &str| is_on(&item[key]).then(|| json!(1));
    edit.hidden = switch("hidden");
    edit.v = switch("v");
    edit.n = switch("n");
    edit.centre = check_centre(&item["c"]);
    edit.style = check_style(item, &edit.kind);
    Ok(edit)
}

/// Keeps what fits this kind of thing: letters have no mirror, and a photo has no letters.
fn check_style(item: &Value, kind: &str) -> EditStyle {
    let number = |key: &str, min: f64, max: f64| limited(item[key].as_number()?, min, max);
    let colour = |key: &str| item[key].as_str().filter(|colour| COLOUR.is_match(colour)).map(str::to_owned);
    // one that is off is as good as none, except where the page itself may have it on
    let on = |key: &str| item[key].as_bool().filter(|on| *on);
    let mut style = EditStyle { shadow: colour("shadow"), ..EditStyle::default() };
    if matches!(kind, "text" | "captions") {
        style.weight = number("weight", 100.0, 900.0);
        (style.italic, style.upper) = (item["italic"].as_bool(), item["upper"].as_bool());
        style.spacing = number("spacing", -0.2, 1.0);
        style.leading = number("leading", 0.6, 3.0);
        style.outline = colour("outline");
        style.outline_width = style.outline.as_ref().and_then(|_| number("outline_width", 1.0, 60.0));
    } else {
        style.border = colour("border");
        style.border_width = style.border.as_ref().and_then(|_| number("border_width", 1.0, 200.0));
        (style.mirror_x, style.mirror_y) = (on("mirror_x"), on("mirror_y"));
    }
    // every caption is another element, and these are worked out for one of them
    if kind != "captions" {
        style.blur = number("blur", 0.0, 80.0);
        style.light = number("light", -1.0, 1.0);
        style.contrast = number("contrast", -1.0, 1.0);
        style.saturation = number("saturation", -1.0, 1.0);
    }
    if kind == "text" {
        style.plate = colour("plate");
    }
    style
}

fn check_path(sent: &Value) -> Result<Vec<Value>, BadEdits> {
    let path = sent.as_array().filter(|path| (1..40).contains(&path.len())).ok_or(BadEdits)?;
    let anchor: String = path[0].as_str().ok_or(BadEdits)?.chars().take(200).collect();
    if !path[1..].iter().all(|step| step.as_u64().is_some_and(|n| n < 9999)) {
        return Err(BadEdits);
    }
    Ok(std::iter::once(json!(anchor)).chain(path[1..].iter().cloned()).collect())
}

/// Leaves out what is no colour or no place.
fn check_parts(sent: &Value) -> Option<Vec<PartColour>> {
    let one = |part: &Value| {
        let kind = part["k"].as_str().filter(|kind| matches!(*kind, "f" | "e" | "t"))?;
        let colour = part["m"].as_str().filter(|colour| PART_COLOUR.is_match(colour))?;
        let places = part["at"].as_array()?.iter().filter_map(Value::as_str).filter(|place| PART.is_match(place));
        let at: Vec<String> = places.take(MAX_PARTS).map(str::to_owned).collect();
        (!at.is_empty()).then(|| PartColour {
            kind: kind.to_owned(),
            at,
            colour: colour.to_owned(),
            gradient: is_on(&part["g"]),
        })
    };
    let kept: Vec<PartColour> = sent.as_array()?.iter().take(MAX_PART_COLOURS).filter_map(one).collect();
    (!kept.is_empty()).then_some(kept)
}

/// The points of every value, in order and within their limits.
fn check_keys(sent: &Value) -> BTreeMap<String, Vec<Key>> {
    let of = |&(name, min, max): &(&str, f64, f64)| {
        let one = |key: &Value| {
            let mut key: Key = serde_json::from_value(key.clone()).ok()?;
            key.value = round(key.value.clamp(min, max), 3);
            (0..=LAST_PICTURE).contains(&key.at).then_some(key)
        };
        let mut keys: Vec<Key> = sent[name].as_array()?.iter().take(MAX_KEYS).filter_map(one).collect();
        keys.sort_by_key(|key| key.at);
        keys.dedup_by_key(|key| key.at);
        (!keys.is_empty()).then(|| (name.to_owned(), keys))
    };
    MOVES.iter().filter_map(of).collect()
}

fn check_centre(sent: &Value) -> Option<Value> {
    let place = sent.as_array().filter(|place| place.len() == 2)?;
    let place: Option<Vec<Number>> = place.iter().map(|n| rounded(usable(n.as_number()?)?, 2)).collect();
    Some(json!(place?))
}

fn usable(number: &Number) -> Option<&Number> {
    number.as_f64().is_some_and(|n| n.abs() < 1e6).then_some(number)
}

/// A whole number stays one, so an unchanged edit is stored the same way again.
fn rounded(number: &Number, digits: usize) -> Option<Number> {
    if number.is_f64() { Number::from_f64(round(number.as_f64()?, digits)) } else { Some(number.clone()) }
}

#[allow(clippy::cast_possible_truncation, reason = "whole limits are small")]
fn limited(number: &Number, min: f64, max: f64) -> Option<Number> {
    let value = usable(number)?.as_f64()?;
    if (min..=max).contains(&value) {
        return rounded(number, 3);
    }
    let limit = value.clamp(min, max);
    if limit.fract() == 0.0 { Some(Number::from(limit as i64)) } else { Number::from_f64(limit) }
}

fn is_on(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(on) => *on,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(list) => !list.is_empty(),
        Value::Object(map) => !map.is_empty(),
    }
}

fn changes_something(edit: &Edit) -> bool {
    !edit.keys.is_empty()
        || [&edit.x, &edit.y, &edit.scale, &edit.rotation, &edit.radius, &edit.opacity].iter().any(|n| n.is_some())
        || [&edit.text, &edit.colour, &edit.font, &edit.align, &edit.picture].iter().any(|t| t.is_some())
        || edit.hidden.is_some()
        || edit.part_colours.is_some()
        || edit.style != EditStyle::default()
}

/// What the agent is told about the edits, empty when there are none.
pub fn describe(edits: &[Edit]) -> String {
    if edits.is_empty() {
        return String::new();
    }
    let lines: Vec<String> = edits.iter().take(MAX_DESCRIBED).map(describe_one).collect();
    format!(
        "\n\nThe person adjusted the following by hand; the app lays it over your page with the tw-edits block at the end of the file. Do not edit or delete that block. Keep these elements (id, class, order, original words) unless they ask to change exactly them:\n{}",
        lines.join("\n")
    )
}

/// Seconds count from the start of the scene.
fn describe_keys(keys: &BTreeMap<String, Vec<Key>>) -> Option<String> {
    let all = || keys.values().flatten().map(|key| key.at);
    #[expect(clippy::cast_precision_loss, reason = "a scene is not that long")]
    let second = |at: i64| at as f64 / 30.0;
    let names = keys.keys().map(|name| match name.as_str() {
        "s" => "size",
        "r" => "rotation",
        "o" => "opacity",
        place => place,
    });
    let (first, last) = (second(all().min()?), second(all().max()?));
    let names = names.collect::<Vec<_>>().join(", ");
    Some(format!("{names} animated by the person from {first:.1}s to {last:.1}s of its scene"))
}

fn describe_style(style: &EditStyle) -> Vec<String> {
    let colours = [
        ("edge around the letters", &style.outline),
        ("box behind the words", &style.plate),
        ("shadow", &style.shadow),
        ("edge", &style.border),
    ];
    let colours = colours.into_iter().filter_map(|(name, colour)| Some(format!("{name} {}", colour.as_ref()?)));
    let numbers = [
        ("weight", &style.weight),
        ("letter spacing in em", &style.spacing),
        ("line height", &style.leading),
        ("blur in px", &style.blur),
        ("brightness", &style.light),
        ("contrast", &style.contrast),
        ("saturation", &style.saturation),
    ];
    let numbers = numbers.into_iter().filter_map(|(name, number)| Some(format!("{name} {}", number.as_ref()?)));
    let switches = [("italic", style.italic), ("capitals", style.upper)]
        .into_iter()
        .filter_map(|(name, on)| Some(format!("{name} {}", if on? { "on" } else { "off" })));
    let mirrored = (style.mirror_x.is_some() || style.mirror_y.is_some()).then(|| "mirrored".to_owned());
    colours.chain(numbers).chain(switches).chain(mirrored).collect()
}

fn describe_one(edit: &Edit) -> String {
    let is_set = |number: &Option<Number>| number.as_ref().and_then(Number::as_f64).is_some_and(|n| n != 0.0);
    let changes = [
        edit.text.as_ref().map(|text| format!("text changed to “{text}”")),
        edit.hidden.as_ref().filter(|h| is_on(h)).map(|_| "hidden".to_owned()),
        (is_set(&edit.x) || is_set(&edit.y)).then(|| "moved".to_owned()),
        edit.scale.as_ref().and_then(Number::as_f64).map(|s| format!("size {:.0}%", s * 100.0)),
        edit.colour.as_ref().map(|colour| format!("color {colour}")),
        edit.part_colours.as_ref().map(|parts| {
            let name = |kind: &str| match kind {
                "f" => "fill",
                "e" => "edge",
                _ => "words",
            };
            let parts: Vec<String> = parts
                .iter()
                .map(|p| {
                    format!("{}{} {}", name(&p.kind), if p.gradient { " gradient in the hue of" } else { "" }, p.colour)
                })
                .collect();
            format!("color of parts: {}", parts.join(", "))
        }),
        edit.picture.as_ref().map(|_| "picture replaced".to_owned()),
        (edit.font.is_some() || edit.align.is_some()).then(|| "type style changed".to_owned()),
        is_set(&edit.rotation).then(|| "rotated".to_owned()),
        edit.opacity.as_ref().and_then(Number::as_f64).map(|o| format!("opacity {:.0}%", o * 100.0)),
        describe_keys(&edit.keys),
    ];
    let mut changes: Vec<String> = changes.into_iter().flatten().collect();
    changes.extend(describe_style(&edit.style));
    let what = match edit.id.as_str() {
        ALL_CAPTIONS => "All captions",
        _ if edit.label.is_empty() => edit.tag.as_deref().unwrap_or_default(),
        _ => &edit.label,
    };
    format!("- {what}: {}", if changes.is_empty() { "small changes".to_owned() } else { changes.join(", ") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_cannot_leave_its_script() {
        let edits = [json!({"i": "m1", "t": "</script><script>alert(1)</script>\u{2028}"})];
        let page = attach("<body>a</BODY>", &edits, false);
        assert!(page.contains("\\u003c/script>\\u003cscript>alert(1)\\u003c/script>\\u2028"));
        assert!(page.ends_with("<!--/tw-edits--></BODY>"));
        assert_eq!(remove(&page), "<body>a</BODY>");
        assert_eq!(attach(&page, &[] as &[Value], false), "<body>a</BODY>");
    }

    #[test]
    fn points_are_kept_in_order_and_within_limits() {
        let edit = json!({"i": "m1", "p": ["#a"], "g": "div", "o": 1.5, "keys": {
            "x": [{"at": 30, "value": 9000, "ease": "out"}, {"at": 0, "value": 1.23456}, {"at": -1, "value": 5}, {"at": 9, "value": "}*{"}],
            "o": [], "color": [{"at": 0, "value": 1}],
        }});
        let kept = check(&json!([edit]), &[]).unwrap();
        let stored = serde_json::to_value(&kept[0]).unwrap();
        assert_eq!(
            stored["keys"],
            json!({"x": [{"at": 0, "value": 1.235, "ease": "smooth"}, {"at": 30, "value": 4000.0, "ease": "out"}]})
        );
        assert_eq!(stored["o"], json!(1));
        assert_eq!(check(&json!([stored]), &[]).unwrap(), kept);
        assert!(describe(&kept).contains("x animated by the person from 0.0s to 1.0s of its scene"));
        let captions = json!([{"i": "cap", "m": "#ffffff", "keys": {"x": [{"at": 0, "value": 1}]}}]);
        assert!(check(&captions, &[]).unwrap()[0].keys.is_empty());
    }

    #[test]
    fn a_style_keeps_what_fits_the_thing() {
        let all = json!({"weight": 2000, "italic": true, "upper": false, "spacing": 0.08, "leading": 1.2, "outline": "#141312",
            "outline_width": 6, "plate": "#ffffff", "shadow": "#000000", "border": "#ff0000", "border_width": 4, "blur": -3,
            "light": 0.5, "mirror_x": true, "mirror_y": false});
        let kept = |id: &str, kind: &str| {
            let mut edit = json!({"i": id, "k": kind, "p": ["#a"], "g": "div"});
            edit.as_object_mut().unwrap().extend(all.as_object().unwrap().clone());
            let kept = check(&json!([edit]), &[]).unwrap();
            let stored = serde_json::to_value(&kept[0]).unwrap();
            assert_eq!(check(&json!([stored]), &[]).unwrap(), kept, "the same when it is stored again");
            assert_eq!(serde_json::from_value::<Edit>(stored).unwrap(), kept[0]);
            serde_json::to_value(&kept[0].style).unwrap()
        };
        assert_eq!(
            kept("m1", "text"),
            json!({"weight": 900, "italic": true, "upper": false, "spacing": 0.08, "leading": 1.2, "outline": "#141312",
                "outline_width": 6, "plate": "#ffffff", "shadow": "#000000", "blur": 0, "light": 0.5})
        );
        assert_eq!(
            kept("m1", "picture"),
            json!({"shadow": "#000000", "border": "#ff0000", "border_width": 4, "blur": 0, "light": 0.5, "mirror_x": true})
        );
        assert!(kept("cap", "captions").get("light").is_none());
        let bad = json!([{"i": "m1", "p": ["#a"], "g": "div", "k": "text", "outline": "red;}", "plate": "url(x)", "weight": "9"}]);
        assert!(check(&bad, &[]).unwrap().is_empty());
        let told = describe(
            &check(&json!([{"i": "m1", "p": ["#a"], "g": "p", "k": "text", "weight": 700, "upper": true}]), &[])
                .unwrap(),
        );
        assert!(told.contains("p: weight 700, capitals on"), "{told}");
    }

    #[test]
    fn fonts_of_the_app_come_along() {
        let home = tempfile::tempdir().unwrap();
        let (assets, kit) = (home.path().join("assets"), home.path().join("kit"));
        std::fs::create_dir_all(assets.join("page")).unwrap();
        std::fs::write(assets.join("page/Anton.ttf"), "font").unwrap();
        let edits =
            |font: &str| check(&json!([{"i": "m1", "p": ["#a"], "g": "p", "k": "text", "f": font}]), &[]).unwrap();
        add_fonts(&edits("Georgia,serif"), &assets, &kit).unwrap();
        assert!(!kit.exists());
        add_fonts(&edits("TW Anton"), &assets, &kit).unwrap();
        assert!(kit.join("Anton.ttf").is_file());
        for (name, (_, file)) in OWN_FONTS {
            assert!(SCRIPT.contains(&format!("\"{name}\": \"{file}\"")), "the page script knows {name}");
        }
    }

    #[test]
    fn unknown_things_do_not_get_through() {
        let good = json!({"i": "m1", "p": ["#a", 2], "g": "div", "m": "#ff0000", "u": "/etc/passwd", "f": "x;}body{", "style": "x"});
        let kept = check(&json!([good]), &["pictures/a.jpg".into()]).unwrap();
        assert_eq!(
            serde_json::to_value(&kept[0]).unwrap(),
            json!({"i": "m1", "k": "visuals", "p": ["#a", 2], "g": "div", "l": "", "d": "", "label": "", "m": "#ff0000"})
        );
        let parts = json!({"i": "m2", "p": ["#a"], "g": "g", "cs": [
            {"k": "f", "at": ["", "0/12", "x}*{"], "m": "#ff000080"}, {"k": "f", "at": ["2"], "m": "#ffd447", "g": 1}, {"k": "e", "at": ["1"], "m": "red;}"}, {"k": "z", "at": ["1"], "m": "#ffffff"},
        ]});
        let kept = check(&json!([parts]), &[]).unwrap();
        assert_eq!(
            serde_json::to_value(&kept[0]).unwrap()["cs"],
            json!([{"k": "f", "at": ["", "0/12"], "m": "#ff000080"}, {"k": "f", "at": ["2"], "m": "#ffd447", "g": true}])
        );
        assert!(describe(&kept).contains("color of parts: fill #ff000080, fill gradient in the hue of #ffd447"));
        for bad in [
            json!({"i": "../x"}),
            json!({"i": "m1", "p": ["#a", -1], "g": "div", "x": 1}),
            json!({"i": "m1", "p": ["#a", true], "g": "div", "x": 1}),
            json!({"i": "m1", "p": [], "g": "div", "x": 1}),
            json!({"i": "m1", "p": ["#a"], "g": "div onload", "x": 1}),
        ] {
            assert_eq!(check(&json!([bad]), &[]), Err(BadEdits), "{bad}");
        }
        assert_eq!(check(&json!(vec![good; 201]), &[]), Err(BadEdits));
    }
}
