//! How one item goes over into the next.

use serde_json::json;
use takeworks_timeline::{Kind, Media, Pose, Refused, Timeline, Way};

/// Clips of 100 and 60 pictures and a photo, one after the other.
fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    for (clip, kind, frames) in [("a", Kind::Video, 100), ("b", Kind::Video, 60), ("photo", Kind::Image, 0)] {
        let media = Media { clip: clip.into(), footage: clip.into(), kind, frames, ..Media::default() };
        timeline.add_media(media);
    }
    run(
        &mut timeline,
        json!([{"do": "add", "media": "m1"}, {"do": "add", "media": "m2"}, {"do": "add", "media": "m3"}]),
    );
    timeline
}

fn run(timeline: &mut Timeline, list: serde_json::Value) {
    timeline.apply(&serde_json::from_value::<Vec<_>>(list).unwrap(), None).unwrap();
}

fn refused(timeline: &mut Timeline, list: serde_json::Value) -> Refused {
    timeline.apply(&serde_json::from_value::<Vec<_>>(list).unwrap(), None).unwrap_err()
}

/// First picture, the one after the last, and what is held on both sides.
fn seen(timeline: &Timeline) -> Vec<(u32, u32, (u32, u32))> {
    timeline.crossings().iter().map(|crossing| (crossing.start(), crossing.end(), crossing.held())).collect()
}

#[test]
fn it_lies_on_both_sides_of_the_cut_and_moves_nothing() {
    let mut t = timeline();
    let ids: Vec<String> = t.items.iter().map(|item| item.id.clone()).collect();
    let before = t.frames();
    run(&mut t, json!([{"do": "transition", "ids": [ids[1], ids[2]], "way": "fade", "length": 20}]));
    assert_eq!(t.frames(), before);
    // whole clips have nothing left at the cut. A photo always has
    assert_eq!(seen(&t), [(90, 110, (10, 10)), (150, 170, (10, 0))]);
    // four pictures left after the first one, and all that is needed before the second one
    run(
        &mut t,
        json!([{"do": "trim", "id": ids[0], "from": 0, "length": 96}, {"do": "trim", "id": ids[1], "from": 30, "length": 30}]),
    );
    assert_eq!(seen(&t)[0], (86, 106, (6, 0)));
    // black needs no more than there is
    run(&mut t, json!([{"do": "transition", "ids": [ids[1]], "way": "black"}]));
    assert_eq!(seen(&t)[0], (86, 106, (0, 0)));
    run(&mut t, json!([{"do": "transition", "ids": [ids[1]], "way": "cut"}]));
    assert_eq!((seen(&t).len(), t.items[1].transition), (1, None));
}

#[test]
fn two_of_them_never_meet_in_a_short_item() {
    let mut t = timeline();
    let ids: Vec<String> = t.items.iter().map(|item| item.id.clone()).collect();
    run(
        &mut t,
        json!([
            {"do": "trim", "id": ids[1], "from": 10, "length": 9},
            {"do": "transition", "ids": [ids[1], ids[2]], "way": "slide", "length": 60},
        ]),
    );
    assert_eq!(seen(&t), [(96, 104, (4, 0)), (105, 113, (0, 0))]);
}

#[test]
fn only_a_part_that_follows_another_has_one() {
    let mut t = timeline();
    let ids: Vec<String> = t.items.iter().map(|item| item.id.clone()).collect();
    assert_eq!(refused(&mut t, json!([{"do": "transition", "ids": [ids[0]]}])), Refused::NothingBefore);
    run(
        &mut t,
        json!([{"do": "transition", "ids": [ids[1]]}, {"do": "split", "id": ids[1], "at": 130}, {"do": "duplicate", "ids": [ids[1]]}]),
    );
    let with = |t: &Timeline| t.items.iter().filter(|item| item.transition.is_some()).count();
    assert_eq!(with(&t), 1);
    // at the very start it waits until something is before it again
    run(&mut t, json!([{"do": "move", "id": ids[1], "index": 0}]));
    assert_eq!((with(&t), seen(&t).len()), (1, 0));
    // over the others it has none
    run(&mut t, json!([{"do": "move", "id": ids[1], "track": "layer"}]));
    assert_eq!(with(&t), 0);
    assert_eq!(refused(&mut t, json!([{"do": "transition", "ids": [ids[1]]}])), Refused::NoCut);
}

#[test]
fn it_starts_and_ends_close_to_a_plain_picture() {
    let mut t = timeline();
    let id = t.items[1].id.clone();
    for way in ["fade", "black", "slide", "zoom"] {
        run(&mut t, json!([{"do": "transition", "ids": [id], "way": way, "length": 40}]));
        let crossings = t.crossings();
        let [first, second] = crossings[0].poses();
        assert_eq!((first.len(), second.len()), (40, 40));
        let far = |pose: &Pose| (pose.x - 0.5).abs().max((pose.scale - 1.0).abs()).max(1.0 - pose.opacity);
        assert!(far(&first[0]) < 0.06 && far(&second[39]) < 0.06, "{way}");
        // the whole frame is covered all the time, or it is black
        let is_covered = |(a, b): (&Pose, &Pose)| match crossings[0].way {
            Way::Slide => (b.x - a.x - 1.0).abs() < 1e-9,
            Way::Black => a.opacity == 0.0 || b.opacity == 0.0,
            _ => a.scale >= 1.0 && b.scale >= 1.0 && a.opacity == 1.0,
        };
        assert!(first.iter().zip(&second).all(is_covered), "{way}");
    }
}

#[test]
fn sound_blending_is_on_by_default_and_for_old_videos() {
    let mut t = timeline();
    let id = t.items[1].id.clone();
    run(&mut t, json!([{"do": "transition", "ids": [id], "way": "fade", "length": 16}]));
    assert!(t.items[1].transition.unwrap().blend_sound);
    assert!(t.crossings()[0].blend_sound);
    // Default true is omitted from JSON; old JSON without blend_sound deserializes as true.
    let saved = serde_json::to_value(&t).unwrap();
    assert!(saved["items"][1]["transition"].get("blend_sound").is_none());
    let loaded: Timeline = serde_json::from_value(saved).unwrap();
    assert!(loaded.items[1].transition.unwrap().blend_sound);
    assert!(loaded.crossings()[0].blend_sound);

    // Turning blend_sound off persists across way/length updates until turned back on or cleared.
    run(&mut t, json!([{"do": "transition", "ids": [id], "blend_sound": false}]));
    assert!(!t.items[1].transition.unwrap().blend_sound);
    assert!(!t.crossings()[0].blend_sound);
    let saved_off = serde_json::to_value(&t).unwrap();
    assert_eq!(saved_off["items"][1]["transition"]["blend_sound"], json!(false));

    run(&mut t, json!([{"do": "transition", "ids": [id], "way": "slide", "length": 24}]));
    let tr = t.items[1].transition.unwrap();
    assert_eq!((tr.way, tr.length, tr.blend_sound), (Way::Slide, 24, false));

    run(&mut t, json!([{"do": "transition", "ids": [id], "blend_sound": true}]));
    assert!(t.items[1].transition.unwrap().blend_sound);
    assert!(t.crossings()[0].blend_sound);
}
