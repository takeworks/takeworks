//! Layers over the main track.

use serde_json::{Value, json};
use takeworks_timeline::{Command, Fit, Kind, Media, Refused, Timeline, Track};

fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    for (clip, kind, frames) in [("a", Kind::Video, 100), ("b", Kind::Video, 60), ("photo", Kind::Image, 0)] {
        let media =
            Media { clip: clip.into(), kind, frames, sound: frames > 0, width: 100, height: 100, ..Media::default() };
        timeline.add_media(media);
    }
    run(&mut timeline, json!([{"do": "add", "media": "m1"}, {"do": "add", "media": "m2"}])).unwrap();
    timeline
}

fn run(timeline: &mut Timeline, commands: Value) -> Result<(), Refused> {
    timeline.apply(&serde_json::from_value::<Vec<Command>>(commands).unwrap(), None)
}

/// Id, row and first picture of every layer, the lowest first.
fn layers(timeline: &Timeline) -> Vec<(String, u32, u32)> {
    let mut all: Vec<_> = timeline.items.iter().filter(|item| item.track == Track::Layer).collect();
    all.sort_by_key(|item| (item.row, item.start));
    all.iter().map(|item| (item.id.clone(), item.row, item.start)).collect()
}

fn add(timeline: &mut Timeline, command: Value) -> String {
    let before: Vec<String> = timeline.items.iter().map(|item| item.id.clone()).collect();
    run(timeline, json!([command])).unwrap();
    timeline.items.iter().find(|item| !before.contains(&item.id)).unwrap().id.clone()
}

fn rows(timeline: &Timeline, ids: &[&String]) -> Vec<u32> {
    ids.iter().map(|id| timeline.items.iter().find(|item| item.id == **id).unwrap().row).collect()
}

#[test]
fn what_is_new_lies_on_top_and_rows_come_and_go() {
    let mut t = timeline();
    let photo = add(&mut t, json!({"do": "add", "media": "m3", "track": "layer", "start": 10}));
    let item = t.items.last().unwrap();
    assert_eq!((item.fit, item.scale, item.length), (Fit::Fit, 0.6, 90));
    let text = add(&mut t, json!({"do": "add_text", "words": "Hi", "start": 50}));
    let circle = add(&mut t, json!({"do": "add_shape", "figure": "circle", "start": 60, "fill": "#ff0000", "x": 0.2}));
    assert_eq!(rows(&t, &[&photo, &text, &circle]), [1, 2, 3]);
    // where nothing else is seen, the lowest row will do
    let later = add(&mut t, json!({"do": "add_shape", "figure": "arrow", "start": 150, "length": 10}));
    assert_eq!(rows(&t, &[&later]), [1]);
    let shape = t.items.last().unwrap().shape.clone().unwrap();
    assert!(shape.fill.is_none() && shape.edge.is_some());

    run(&mut t, json!([{"do": "delete", "ids": [text]}])).unwrap();
    assert_eq!(rows(&t, &[&photo, &circle]), [1, 2], "an empty row is gone");
    // a new row between the two
    let between = add(&mut t, json!({"do": "add_text", "words": "Between", "start": 0, "row": 1, "new_row": true}));
    assert_eq!(rows(&t, &[&photo, &between, &circle]), [1, 2, 3]);
    let lowest = add(&mut t, json!({"do": "add_text", "words": "Low", "start": 0, "row": 0, "new_row": true}));
    assert_eq!(rows(&t, &[&lowest, &photo, &between, &circle]), [1, 2, 3, 4]);
}

#[test]
fn two_things_never_share_a_row_at_the_same_time() {
    let mut t = timeline();
    let first = add(&mut t, json!({"do": "add_text", "words": "1", "start": 0, "length": 30}));
    let second = add(&mut t, json!({"do": "add_text", "words": "2", "start": 40, "length": 30, "row": 1}));
    assert_eq!(rows(&t, &[&first, &second]), [1, 1]);
    // the one that is moved makes way
    run(&mut t, json!([{"do": "move", "id": first, "start": 45}])).unwrap();
    assert_eq!(rows(&t, &[&first, &second]), [2, 1]);
    run(&mut t, json!([{"do": "move", "id": first, "start": 0, "row": 1}])).unwrap();
    assert_eq!(layers(&t), [(first.clone(), 1, 0), (second.clone(), 1, 40)]);
    run(&mut t, json!([{"do": "trim", "id": first, "start": 0, "length": 41}])).unwrap();
    assert_eq!(rows(&t, &[&first, &second]), [2, 1]);

    // and layers that come together because the clip under them is gone
    let mut t = timeline();
    let first = add(&mut t, json!({"do": "add_text", "words": "1", "start": 90, "length": 30}));
    let second = add(&mut t, json!({"do": "add_text", "words": "2", "start": 125, "length": 30, "row": 1}));
    let clip = t.items[1].id.clone();
    run(&mut t, json!([{"do": "delete", "ids": [clip]}])).unwrap();
    let all = layers(&t);
    assert!(all[0].2 < all[1].2 + 30 && all[1].2 < all[0].2 + 30);
    assert_eq!(rows(&t, &[&first, &second]), [1, 2]);
}

#[test]
fn layers_change_places() {
    let mut t = timeline();
    let ids: Vec<String> = ["a", "b", "c", "d"]
        .iter()
        .map(|words| add(&mut t, json!({"do": "add_text", "words": words, "start": 0})))
        .collect();
    let [a, b, c, d] = ids.iter().collect::<Vec<_>>().try_into().unwrap();
    let mut order = |ids: Value, to: &str| {
        run(&mut t, json!([{"do": "order", "ids": ids, "to": to}])).unwrap();
        let mut all = layers(&t);
        all.sort_by_key(|layer| layer.1);
        all.into_iter().map(|layer| layer.0).collect::<Vec<_>>()
    };
    let is = |found: Vec<String>, wanted: [&String; 4]| assert_eq!(found.iter().collect::<Vec<_>>(), wanted);
    is(order(json!([a]), "forward"), [b, a, c, d]);
    is(order(json!([d]), "backward"), [b, a, d, c]);
    is(order(json!([b]), "front"), [a, d, c, b]);
    is(order(json!([c]), "back"), [c, a, d, b]);
    is(order(json!([c]), "back"), [c, a, d, b]);
    is(order(json!([c, a]), "front"), [d, b, c, a]);
    is(order(json!([d, b]), "forward"), [c, d, b, a]);
    is(order(json!([b, a]), "back"), [b, a, c, d]);
    let clip = t.items[0].id.clone();
    assert_eq!(run(&mut t, json!([{"do": "order", "ids": [clip], "to": "front"}])), Err(Refused::NoLayer));
}

#[test]
fn a_row_is_hidden_and_locked_as_a_whole() {
    let mut t = timeline();
    let first = add(&mut t, json!({"do": "add_text", "words": "1", "start": 0, "length": 30}));
    let second = add(&mut t, json!({"do": "add_text", "words": "2", "start": 40, "length": 30, "row": 1}));
    run(&mut t, json!([{"do": "row", "track": "layer", "row": 1, "hidden": true}])).unwrap();
    assert!(t.layers().is_empty() && t.writings().is_empty());
    // what is put there is hidden too, and what is added by itself goes where it is seen
    let new = add(&mut t, json!({"do": "add_text", "words": "3", "start": 100, "length": 10}));
    let there = add(&mut t, json!({"do": "add_text", "words": "4", "start": 120, "length": 10, "row": 1}));
    let hidden = |id: &String| t.items.iter().find(|item| item.id == *id).unwrap().hidden;
    assert!(!hidden(&new) && hidden(&there) && hidden(&first) && hidden(&second));

    run(&mut t, json!([{"do": "row", "track": "layer", "row": 1, "hidden": false, "locked": true}])).unwrap();
    for refused in [
        json!([{"do": "delete", "ids": [first]}]),
        json!([{"do": "set", "ids": [second], "x": 0.1}]),
        json!([{"do": "add_text", "words": "5", "row": 1, "start": 80, "length": 5}]),
        json!([{"do": "move", "id": new, "row": 1, "start": 80}]),
    ] {
        assert_eq!(run(&mut t, refused.clone()), Err(Refused::Locked), "{refused}");
    }
    // it still moves with the picture under it
    let clip = t.items[0].id.clone();
    run(&mut t, json!([{"do": "move", "id": clip, "index": 1}])).unwrap();
    assert_eq!(t.items.iter().find(|item| item.id == first).unwrap().start, 60);

    run(&mut t, json!([{"do": "row", "track": "main", "silent": true}])).unwrap();
    assert!(t.placed().iter().all(|part| !part.is_heard()));
}

#[test]
fn a_photo_goes_up_and_comes_back() {
    let mut t = timeline();
    let clip = t.items[0].id.clone();
    // a clip as well, with the part of it that is used
    run(&mut t, json!([{"do": "split", "id": clip, "at": 20}])).unwrap();
    let rest = t.items[1].clone();
    run(&mut t, json!([{"do": "move", "id": rest.id, "track": "layer", "start": 5}])).unwrap();
    let up = t.items.iter().find(|item| item.id == rest.id).unwrap();
    assert_eq!((up.track, up.start, up.from, up.length), (Track::Layer, 5, rest.from, rest.length));
    let mut t = Timeline::default();
    t.add_media(Media { clip: "a".into(), kind: Kind::Image, width: 100, height: 100, ..Media::default() });
    let a = add(&mut t, json!({"do": "add", "media": "m1"}));
    let b = add(&mut t, json!({"do": "add", "media": "m1"}));
    run(&mut t, json!([{"do": "move", "id": a, "track": "layer", "start": 15}])).unwrap();
    let find = |t: &Timeline, id: &String| t.items.iter().find(|item| item.id == *id).unwrap().clone();
    let up = find(&t, &a);
    assert_eq!((up.track, up.row, up.start, up.fit, up.scale), (Track::Layer, 1, 15, Fit::Fit, 0.6));
    assert_eq!(run(&mut t, json!([{"do": "move", "id": b, "track": "layer"}])), Err(Refused::LastPicture));
    run(&mut t, json!([{"do": "move", "id": a, "track": "main", "index": 0}])).unwrap();
    let down = find(&t, &a);
    assert_eq!((down.track, down.row, down.fit, down.scale), (Track::Main, 0, Fit::Fill, 1.0));
    assert_eq!(t.items.iter().map(|item| &item.id).collect::<Vec<_>>(), [&a, &b]);
    let text = add(&mut t, json!({"do": "add_text", "words": "1"}));
    assert_eq!(run(&mut t, json!([{"do": "move", "id": text, "track": "main"}])), Err(Refused::WrongTrack));
}

#[test]
fn an_object_is_changed_like_everything_else() {
    let mut t = timeline();
    let id =
        add(&mut t, json!({"do": "add_shape", "figure": "rectangle", "round": 0.4, "edge": "#141312", "thick": 6}));
    run(&mut t, json!([{"do": "set", "ids": [id], "fill": null, "wide": 99999, "rotation": 20, "opacity": 0.5}]))
        .unwrap();
    let item = t.items.last().unwrap();
    let shape = item.shape.clone().unwrap();
    assert_eq!((shape.fill, shape.wide, item.round, item.rotation, item.opacity), (None, 4000.0, 0.4, 20.0, 0.5));
    let refused = |t: &mut Timeline, look: Value| {
        let mut command = json!({"do": "set", "ids": [id]});
        command.as_object_mut().unwrap().extend(look.as_object().unwrap().clone());
        run(t, json!([command])).unwrap_err()
    };
    assert_eq!(refused(&mut t, json!({"crop": {"left": 0.1}})), Refused::NoPicture);
    assert_eq!(refused(&mut t, json!({"words": "Hi"})), Refused::NoText);
    let clip = t.items[0].id.clone();
    assert_eq!(run(&mut t, json!([{"do": "set", "ids": [clip], "wide": 10}])), Err(Refused::NoShape));
    run(&mut t, json!([{"do": "animate", "ids": [id], "motion": "pop_in"}, {"do": "split", "id": id, "at": 30}]))
        .unwrap();
    assert_eq!(layers(&t).len(), 2);
}

#[test]
fn texts_of_an_older_version_get_rows() {
    let item =
        |id: &str, start: u32| json!({"id": id, "track": "text", "start": start, "length": 30, "text": {"words": id}});
    let old = json!({"items": [item("i1", 0), item("i2", 10), item("i3", 50), item("i4", 5)]});
    let t: Timeline = serde_json::from_value(old).unwrap();
    let t = t.with_rows();
    let ids = ["i1", "i2", "i3", "i4"].map(String::from);
    assert_eq!(rows(&t, &ids.iter().collect::<Vec<_>>()), [1, 2, 1, 3], "the later one stays on top");
    assert_eq!(t.clone().with_rows(), t);
}

#[test]
fn an_object_has_a_second_colour_and_a_shadow() {
    let mut t = timeline();
    let id = add(&mut t, json!({"do": "add_shape", "figure": "star", "fill_to": "#ff7a3d", "fill_angle": -90}));
    let shape = |t: &Timeline| serde_json::to_value(t.items.last().unwrap().shape.clone().unwrap()).unwrap();
    assert_eq!(shape(&t)["fill_angle"], 270.0);
    assert!(shape(&t).get("dash").is_none() && shape(&t).get("under").is_none());
    run(&mut t, json!([{"do": "set", "ids": [id], "dash": "dotted", "under": "#141312", "edge": "#ffffff"}])).unwrap();
    assert_eq!((&shape(&t)["dash"], &shape(&t)["under"]), (&json!("dotted"), &json!("#141312")));
    // without a colour inside there is nothing to go over to another one
    run(&mut t, json!([{"do": "set", "ids": [id], "fill": null, "under": null}])).unwrap();
    assert!(shape(&t).get("fill_to").is_none() && shape(&t).get("under").is_none());
}
