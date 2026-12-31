//! Compares the pages of cut videos with those the Python code before them made. `fixtures/pages.json` holds pages of
//! invented videos; the scripts of the app are replaced by their names in it.

use serde_json::{Map, Value};
use takeworks_page::{CutPage, captions::CaptionStyle, keep_typed_captions, looks::Look, restyle, retime};
use takeworks_video::Video;

struct Fixtures(Value);

impl Fixtures {
    fn read() -> Self {
        Self(serde_json::from_str(include_str!("fixtures/pages.json")).unwrap())
    }

    fn cases(&self, group: &str) -> &[Value] {
        self.0[group].as_array().unwrap()
    }

    /// A case holds what differs from the first video.
    fn video(&self, case: &Value) -> Video {
        let mut all: Map<String, Value> = self.0["base"].as_object().unwrap().clone();
        all.extend(case["video"].as_object().unwrap().clone());
        all.retain(|_, value| !value.is_null());
        serde_json::from_value(Value::Object(all)).unwrap()
    }

    fn joins(&self) -> Vec<usize> {
        self.0["pieces"].as_array().unwrap().iter().map(|piece| piece["g"].as_u64().unwrap() as usize).collect()
    }
}

/// Puts names in the place of the scripts, or the scripts in the place of the names.
fn scripts(page: &str, hide: bool) -> String {
    let all = [
        ("@footage", include_str!("../src/assets/footage.js")),
        ("@captions", include_str!("../src/assets/captions.js")),
        ("@looks", include_str!("../src/assets/looks.js")),
    ];
    all.iter().fold(
        page.to_owned(),
        |page, (name, script)| {
            if hide { page.replace(script, name) } else { page.replace(name, script) }
        },
    )
}

fn style(case: &Value) -> Option<CaptionStyle> {
    case["style"].as_str().and_then(CaptionStyle::from_id)
}

fn assert_page(ours: &str, theirs: &Value, name: &str) {
    let ours = scripts(ours, true);
    for (ours, theirs) in ours.lines().zip(theirs.as_str().unwrap().lines()) {
        assert_eq!(ours, theirs, "{name}");
    }
    assert_eq!(ours, theirs.as_str().unwrap(), "{name}");
}

#[test]
fn pages_are_the_same() {
    let fixtures = Fixtures::read();
    for case in fixtures.cases("pages") {
        let look = case["look"].as_str().and_then(Look::from_id);
        let (video, joins) = (fixtures.video(case), fixtures.joins());
        let drawn = CutPage { video: &video, joins: &joins, captions: style(case), look }.draw();
        let name = case["name"].as_str().unwrap();
        assert_page(&drawn.page, &case["page"], name);
        assert_eq!(serde_json::to_value(drawn.key_words).unwrap(), case["key_words"], "{name}");
    }
}

#[test]
fn captions_move_onto_a_page_that_stays() {
    let fixtures = Fixtures::read();
    for case in fixtures.cases("swaps") {
        let (video, joins) = (fixtures.video(case), fixtures.joins());
        let cut = CutPage { video: &video, joins: &joins, captions: style(case), look: None };
        let page = cut.draw_captions_on(&scripts(case["before"].as_str().unwrap(), false));
        assert_eq!(page.is_some(), case["done"], "{}", case["name"]);
        if let Some(page) = page {
            assert_page(&page, &case["page"], case["name"].as_str().unwrap());
        }
    }
}

#[test]
fn captions_of_a_drawn_page_get_a_style() {
    let fixtures = Fixtures::read();
    for case in fixtures.cases("drawn_swaps") {
        let mut video = fixtures.video(case);
        let page = style(case).and_then(|style| restyle(case["before"].as_str().unwrap(), &mut video, style));
        assert_eq!(page.is_some(), case["done"], "{}", case["name"]);
        if let Some(page) = page {
            assert_page(&page, &case["page"], case["name"].as_str().unwrap());
        }
    }
}

/// The fields a case says are different now, and the others as they were.
fn assert_changes(video: &Video, before: &Video, case: &Value, fields: &[&str]) {
    let (now, before) = (serde_json::to_value(video).unwrap(), serde_json::to_value(before).unwrap());
    for field in fields {
        let expected = case["after"].get(field).unwrap_or(&before[field]);
        let is_empty = |value: &Value| value.is_null() || value.as_array().is_some_and(Vec::is_empty);
        if !(is_empty(expected) && is_empty(&now[field])) {
            assert_eq!(&now[field], expected, "{} {field}", case["name"]);
        }
    }
}

#[test]
fn typed_words_move_into_the_sentences() {
    let fixtures = Fixtures::read();
    for case in fixtures.cases("typed") {
        let before = fixtures.video(case);
        let mut video = before.clone();
        keep_typed_captions(case["before"].as_str().unwrap(), &mut video);
        assert_changes(&video, &before, case, &["sentences", "manual_edits"]);
    }
}

#[test]
fn times_on_the_page_follow_their_words() {
    let fixtures = Fixtures::read();
    for case in fixtures.cases("retimed") {
        let mut video = fixtures.video(case);
        let old: Vec<f64> = video.sentences.iter().flat_map(|sentence| sentence.words.clone()).collect();
        video.sentences = serde_json::from_value(case["after"]["sentences"].clone()).unwrap();
        assert_page(&retime(case["before"].as_str().unwrap(), &old, &video).unwrap(), &case["page"], "retimed");
    }
}
