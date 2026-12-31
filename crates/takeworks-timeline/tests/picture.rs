//! What is done to the picture of an item itself.

use serde_json::json;
use takeworks_timeline::{Behind, Color, Command, Crop, Filter, Kind, Media, Page, PageScene, Refused, Timeline, Tone};

fn command(value: serde_json::Value) -> Command {
    serde_json::from_value(value).unwrap()
}

/// A clip, and a text over it.
fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    let clip = Media { kind: Kind::Video, frames: 300, width: 1920, height: 1080, ..Media::default() };
    let clip = timeline.add_media(clip);
    let commands = [json!({"do": "add", "media": clip}), json!({"do": "add_text", "words": "Ice"})].map(command);
    timeline.apply(&commands, None).unwrap();
    timeline
}

fn set(timeline: &mut Timeline, id: &str, look: serde_json::Value) -> Result<(), Refused> {
    let mut value = json!({"do": "set", "ids": [id]});
    value.as_object_mut().unwrap().extend(look.as_object().unwrap().clone());
    timeline.apply(&[command(value)], None)
}

#[test]
fn a_picture_that_is_as_it_came_is_written_as_before() {
    let mut timeline = timeline();
    let before = serde_json::to_value(&timeline.items[0]).unwrap();
    for name in ["crop", "mirror_x", "round", "behind", "tone"] {
        assert!(before.get(name).is_none(), "{name}");
    }
    let id = timeline.items[0].id.clone();
    let look = json!({"crop": {"left": 0.25}, "mirror_x": true, "round": 0.2, "behind": "blur", "filter": "warm"});
    set(&mut timeline, &id, look).unwrap();
    let written = serde_json::to_string(&timeline).unwrap();
    assert_eq!(serde_json::from_str::<Timeline>(&written).unwrap(), timeline);
    let usual = json!({"crop": {}, "mirror_x": false, "round": 0, "behind": "#000000", "filter": "none"});
    set(&mut timeline, &id, usual).unwrap();
    assert_eq!(serde_json::to_value(&timeline.items[0]).unwrap(), before);
}

#[test]
fn values_stay_within_what_can_be_drawn() {
    let mut timeline = timeline();
    let id = timeline.items[0].id.clone();
    set(&mut timeline, &id, json!({"crop": {"left": 0.7, "right": 0.7, "top": -1.0}, "round": 7})).unwrap();
    let Crop { left, top, right, bottom } = timeline.items[0].crop;
    assert!((0.699..=0.7).contains(&left) && (0.2..=0.25).contains(&right) && top == 0.0 && bottom == 0.0);
    // whole pairs of pixels
    assert!([left, right].iter().all(|part| (part * 960.0 - (part * 960.0).round()).abs() < 1e-9));
    assert_eq!(timeline.items[0].round, 1.0);

    // one colour value changes, the others stay
    set(&mut timeline, &id, json!({"filter": "vivid"})).unwrap();
    set(&mut timeline, &id, json!({"tone": {"warmth": -3}})).unwrap();
    assert_eq!(timeline.items[0].tone, Tone { warmth: -1.0, ..Filter::Vivid.tone() });
    set(&mut timeline, &id, json!({"behind": "#ff8000"})).unwrap();
    assert_eq!(timeline.items[0].behind, Behind::Color(Color([255, 128, 0])));
    assert!(serde_json::from_value::<Command>(json!({"do": "set", "ids": [], "behind": "red"})).is_err());
}

#[test]
fn only_a_picture_has_one() {
    let mut timeline = timeline();
    let text = timeline.items[1].id.clone();
    assert_eq!(set(&mut timeline, &text, json!({"round": 0.5})), Err(Refused::NoPicture));
    let scene = PageScene { name: "Ice".into(), frames: 60, ..PageScene::default() };
    let mut drawn = Timeline::of_page(&Page { scenes: vec![scene], ..Page::default() });
    let id = drawn.items[0].id.clone();
    assert_eq!(set(&mut drawn, &id, json!({"mirror_x": true})), Err(Refused::DrawnScene));
    assert_eq!(set(&mut drawn, &id, json!({"behind": "blur"})), Err(Refused::DrawnScene));
    set(&mut drawn, &id, json!({"round": 0.1, "behind": "#ffffff", "tone": {"light": 0.2}})).unwrap();
    assert!(!drawn.is_as_drawn());
}

#[test]
fn colours_that_do_not_change_are_the_same_ones() {
    let matrix = Tone::default().matrix();
    for (to, row) in matrix.iter().enumerate() {
        for (from, part) in row.iter().enumerate() {
            assert!((part - if from == to { 1.0 } else { 0.0 }).abs() < 1e-12);
        }
    }
    // grey stays grey without colours, and black and white have no other colour
    for row in Filter::Mono.tone().matrix() {
        assert_eq!(row, Filter::Mono.tone().matrix()[0]);
    }
    // what the file can mix
    for i in 0..16 {
        let part = |bit: u32| if i >> bit & 1 == 1 { 1.0 } else { -1.0 };
        let tone = Tone { light: part(0), contrast: part(1), saturation: part(2), warmth: part(3) };
        assert!(tone.matrix().iter().flatten().all(|part| part.abs() < 4.0));
    }
}
