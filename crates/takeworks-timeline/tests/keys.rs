//! Movement: what an item is at each picture, and that no cut changes it.

use serde_json::json;
use takeworks_timeline::{Command, History, Kind, Media, Placed, Pose, Property, Refused, Timeline, Track};

fn command(value: serde_json::Value) -> Command {
    serde_json::from_value(value).unwrap()
}

/// A clip of 300 pictures, a photo of 90, and a text over both.
fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    let clip = Media { clip: "a".into(), kind: Kind::Video, frames: 300, sound: true, ..Media::default() };
    let photo = Media { clip: "b".into(), kind: Kind::Image, ..Media::default() };
    let (clip, photo) = (timeline.add_media(clip), timeline.add_media(photo));
    let commands = [
        command(json!({"do": "add", "media": clip})),
        command(json!({"do": "add", "media": photo})),
        command(json!({"do": "add_text", "start": 100, "length": 100, "words": "Ice"})),
    ];
    timeline.apply(&commands, None).unwrap();
    timeline
}

fn change(timeline: &mut Timeline, value: serde_json::Value) {
    timeline.apply(&[command(value)], None).unwrap();
}

/// What is seen on a track at a picture of the video.
fn pose(timeline: &Timeline, track: Track, at: u32) -> Pose {
    let is_there = |part: &Placed| part.item.track == track && part.start <= at && at < part.end();
    let part = timeline.placed().into_iter().find(is_there).unwrap();
    part.item.pose(part.media, at - part.start)
}

fn poses(timeline: &Timeline, track: Track, pictures: std::ops::Range<u32>) -> Vec<Pose> {
    pictures.map(|at| pose(timeline, track, at)).collect()
}

#[test]
fn a_value_goes_from_key_to_key() {
    let mut timeline = timeline();
    let id = timeline.items[0].id.clone();
    change(&mut timeline, json!({"do": "key", "id": id, "at": 30, "scale": 1.0, "ease": "linear"}));
    change(&mut timeline, json!({"do": "key", "id": id, "at": 60, "scale": 2.0, "x": 0.2}));
    let scale = |timeline: &Timeline, at| pose(timeline, Track::Main, at).scale;
    assert_eq!([0, 30, 45, 60, 299].map(|at| scale(&timeline, at)), [1.0, 1.0, 1.5, 2.0, 2.0]);
    assert_eq!(pose(&timeline, Track::Main, 0).x, 0.2, "one key is the same all the time");

    // another way to get there
    for (ease, half) in [("smooth", 1.5), ("in", 1.25), ("out", 1.75), ("hold", 1.0)] {
        change(&mut timeline, json!({"do": "key", "id": id, "at": 30, "ease": ease}));
        assert_eq!(scale(&timeline, 45), half, "{ease}");
        assert_eq!(scale(&timeline, 60), 2.0);
    }
    change(&mut timeline, json!({"do": "move_key", "id": id, "at": 60, "to": 40}));
    assert_eq!((scale(&timeline, 39), scale(&timeline, 40)), (1.0, 2.0));
    change(&mut timeline, json!({"do": "delete_key", "id": id, "at": 40}));
    assert_eq!(scale(&timeline, 200), 1.0);
    // the last key leaves its value
    assert_eq!(pose(&timeline, Track::Main, 200).x, 0.2);

    let refused = |timeline: &mut Timeline, value| timeline.apply(&[command(value)], None).unwrap_err();
    assert_eq!(refused(&mut timeline, json!({"do": "key", "id": id, "at": 300, "scale": 2.0})), Refused::NotThere);
    assert_eq!(refused(&mut timeline, json!({"do": "delete_key", "id": id, "at": 31})), Refused::NoKey);
    let text = timeline.items[2].id.clone();
    assert_eq!(refused(&mut timeline, json!({"do": "key", "id": text, "at": 120, "volume": 1.0})), Refused::NotMovable);
}

#[test]
fn no_cut_changes_a_movement() {
    for motion in ["zoom_in", "zoom_out", "pan_left", "pan_right", "pop_in", "fade_in", "fade_out"] {
        let mut timeline = timeline();
        let ids: Vec<String> = timeline.items.iter().map(|item| item.id.clone()).collect();
        change(&mut timeline, json!({"do": "animate", "ids": ids, "motion": motion}));
        let (main, text) = (poses(&timeline, Track::Main, 0..390), poses(&timeline, Track::Layer, 100..200));
        assert!(main[..300].windows(2).any(|pair| pair[0] != pair[1]), "{motion} moves");

        // clip, photo and text in two pieces each
        for (id, at) in ids.iter().zip([7, 345, 111]) {
            change(&mut timeline, json!({"do": "split", "id": id, "at": at}));
        }
        assert_eq!(poses(&timeline, Track::Main, 0..390), main, "{motion}");
        assert_eq!(poses(&timeline, Track::Layer, 100..200), text, "{motion}");

        // a trim at the start takes pictures away and moves nothing against them
        let clip = timeline.items.iter().find(|item| item.track == Track::Main && item.from == 7).unwrap().id.clone();
        change(&mut timeline, json!({"do": "trim", "id": clip, "from": 27, "length": 273}));
        assert_eq!(poses(&timeline, Track::Main, 7..280), main[27..300], "{motion}");
        let words = timeline.items.iter().rfind(|item| item.track == Track::Layer).unwrap();
        let (words, start) = (words.id.clone(), words.start);
        let before = pose(&timeline, Track::Layer, start + 20);
        change(&mut timeline, json!({"do": "trim", "id": words, "start": start + 10, "length": 60}));
        assert_eq!(pose(&timeline, Track::Layer, start + 20), before, "{motion}");
    }
}

#[test]
fn movements_go_together_and_can_be_taken_away() {
    let mut timeline = timeline();
    let text = timeline.items[2].id.clone();
    let still = pose(&timeline, Track::Layer, 150);
    for motion in ["zoom_in", "fade_in", "fade_out"] {
        change(&mut timeline, json!({"do": "animate", "ids": [text], "motion": motion}));
    }
    let seen = |at| pose(&timeline, Track::Layer, at);
    assert_eq!((seen(100).opacity, seen(150).opacity, seen(199).opacity), (0.0, 1.0, 0.0));
    assert!(seen(100).scale == 1.0 && seen(199).scale > 1.1);
    change(&mut timeline, json!({"do": "animate", "ids": [text]}));
    assert_eq!(poses(&timeline, Track::Layer, 100..200), vec![still; 100]);

    // a pan never shows what is beside the picture
    let clip = timeline.items[0].id.clone();
    change(&mut timeline, json!({"do": "animate", "ids": [clip], "motion": "pan_right"}));
    for pose in poses(&timeline, Track::Main, 0..300) {
        assert!((pose.x - 0.5).abs() <= (pose.scale - 1.0) / 2.0 + 1e-9, "{pose:?}");
    }
    // what is set for all of it moves no more
    change(&mut timeline, json!({"do": "set", "ids": [clip], "scale": 1.5, "x": 0.5}));
    assert_eq!(pose(&timeline, Track::Main, 0), pose(&timeline, Track::Main, 299));
}

/// What a window makes of the points it gets.
fn straight(points: &[(i64, f64)], at: i64) -> f64 {
    let next = points.partition_point(|point| point.0 <= at);
    if next == 0 || next == points.len() {
        return points[next.saturating_sub(1)].1;
    }
    let (from, to) = (points[next - 1], points[next]);
    from.1 + (to.1 - from.1) * (at - from.0) as f64 / (to.0 - from.0) as f64
}

#[test]
fn a_window_shows_what_the_file_has() {
    for ease in ["linear", "smooth", "in", "out", "hold"] {
        let mut timeline = timeline();
        let id = timeline.items[0].id.clone();
        change(&mut timeline, json!({"do": "trim", "id": id, "from": 20, "length": 280}));
        for (at, scale, turn) in [(0, 0.3, 0.0), (90, 4.0, 720.0), (91, 1.0, 5.0), (279, 1.2, -90.0)] {
            let key = json!({"do": "key", "id": id, "at": at, "scale": scale, "rotation": turn, "x": scale / 4.0, "opacity": scale / 4.0, "ease": ease});
            change(&mut timeline, key);
        }
        let paths = timeline.items[0].paths();
        for at in 0..280 {
            let (pose, shown) = (pose(&timeline, Track::Main, at), |of| straight(&paths[&of], i64::from(at) + 20));
            assert!((shown(Property::Scale) - pose.scale).abs() < 0.0005, "{ease} {at}");
            assert!(
                (shown(Property::X) - pose.x).abs() < 0.0005 && (shown(Property::Opacity) - pose.opacity).abs() < 0.004
            );
            assert!((shown(Property::Rotation) - pose.rotation).abs() < 0.05);
        }
        let points: usize = paths.values().map(Vec::len).sum();
        assert!(points < 700, "{ease}: {points}");
    }
}

#[test]
fn every_step_can_be_taken_back_and_older_videos_stay_as_they_are() {
    let mut timeline = timeline();
    let old = serde_json::to_value(&timeline).unwrap();
    for field in ["keys", "scale", "rotation", "opacity"] {
        assert!(old["items"][0].get(field).is_none(), "{field} is written only when somebody used it");
    }
    let (mut history, before, id) = (History::default(), timeline.clone(), timeline.items[0].id.clone());
    change(&mut timeline, json!({"do": "animate", "ids": [id], "motion": "pop_in"}));
    let saved: Timeline = serde_json::from_value(serde_json::to_value(&timeline).unwrap()).unwrap();
    assert_eq!(saved, timeline);
    history.keep(before.items.clone());
    assert!(history.undo(&mut timeline));
    assert_eq!(timeline.items, before.items);
}
