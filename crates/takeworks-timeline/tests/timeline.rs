//! What people do with a timeline.

use serde_json::json;
use takeworks_timeline::{Color, Command, Fit, History, Kind, Media, Refused, Timeline, Track};

/// A clip of 100 pictures, one of 60, a photo and a sound of 50.
fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    for (clip, kind, frames) in
        [("a", Kind::Video, 100), ("b", Kind::Video, 60), ("photo", Kind::Image, 0), ("beep", Kind::Audio, 50)]
    {
        let sound = kind != Kind::Image;
        timeline.add_media(Media { clip: clip.into(), kind, frames, sound, ..Media::default() });
    }
    run(
        &mut timeline,
        json!([{"do": "add", "media": "m1"}, {"do": "add", "media": "m2"}, {"do": "add", "media": "m3"}]),
    );
    timeline
}

fn commands(list: serde_json::Value) -> Vec<Command> {
    serde_json::from_value(list).unwrap()
}

fn run(timeline: &mut Timeline, list: serde_json::Value) {
    timeline.apply(&commands(list), None).unwrap();
}

/// Name, start, first picture of the file, and length of everything on a track.
fn on(timeline: &Timeline, track: Track) -> Vec<(String, u32, u32, u32)> {
    let placed = timeline.placed().into_iter().filter(|placed| placed.item.track == track);
    placed.map(|p| (p.media.clip.clone(), p.start, p.item.from, p.item.length)).collect()
}

fn part(clip: &str, start: u32, from: u32, length: u32) -> (String, u32, u32, u32) {
    (clip.into(), start, from, length)
}

#[test]
fn the_picture_never_has_a_gap() {
    let mut t = timeline();
    assert_eq!(on(&t, Track::Main), [part("a", 0, 0, 100), part("b", 100, 0, 60), part("photo", 160, 0, 90)]);
    assert_eq!((t.frames(), t.seconds()), (250, 250.0 / 30.0));
    run(&mut t, json!([{"do": "trim", "id": "i5", "from": 20, "length": 40}]));
    assert_eq!(on(&t, Track::Main), [part("a", 0, 20, 40), part("b", 40, 0, 60), part("photo", 100, 0, 90)]);
    run(&mut t, json!([{"do": "move", "id": "i7", "index": 0}]));
    assert_eq!(on(&t, Track::Main), [part("photo", 0, 0, 90), part("a", 90, 20, 40), part("b", 130, 0, 60)]);
    run(&mut t, json!([{"do": "move", "id": "i7", "index": 1}, {"do": "delete", "ids": ["i5"]}]));
    assert_eq!(on(&t, Track::Main), [part("photo", 0, 0, 90), part("b", 90, 0, 60)]);
    run(&mut t, json!([{"do": "add", "media": "m1", "index": 1}]));
    assert_eq!(on(&t, Track::Main)[1], part("a", 90, 0, 100));
}

#[test]
fn an_item_is_split_at_the_playhead() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "set", "ids": ["i6"], "fade_in": 10, "fade_out": 40, "fit": "fit"}]));
    run(&mut t, json!([{"do": "split", "id": "i6", "at": 130}]));
    assert_eq!(on(&t, Track::Main)[1..3], [part("b", 100, 0, 30), part("b", 130, 30, 30)]);
    let [first, second] = &t.items[1..3] else { panic!() };
    assert_eq!([first.fade_in, first.fade_out, second.fade_in, second.fade_out], [10, 0, 0, 30]);
    assert_eq!((second.fit, t.frames()), (Fit::Fit, 250));
    // a photo is the same everywhere
    run(&mut t, json!([{"do": "split", "id": "i7", "at": 200}]));
    assert_eq!(on(&t, Track::Main)[4], part("photo", 200, 0, 50));
    for (id, at, why) in [
        ("i5", 1, Refused::TooShort),
        ("i5", 99, Refused::TooShort),
        ("i5", 180, Refused::TooShort),
        ("x", 5, Refused::NoItem),
    ] {
        let split = Command::Split { id: id.into(), at };
        assert_eq!(t.apply(&[split], None), Err(why), "{id} at {at}");
    }
}

#[test]
fn nothing_goes_past_its_file() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "trim", "id": "i5", "from": 90, "length": 900}]));
    assert_eq!(on(&t, Track::Main)[0], part("a", 0, 90, 10));
    run(&mut t, json!([{"do": "trim", "id": "i5", "from": 4000, "length": 0}]));
    assert_eq!(on(&t, Track::Main)[0], part("a", 0, 97, 3));
    run(&mut t, json!([{"do": "trim", "id": "i7", "from": 5, "length": 400}]));
    assert_eq!(on(&t, Track::Main)[2], part("photo", 63, 0, 400));
    run(&mut t, json!([{"do": "set", "ids": ["i6"], "volume": 99, "fade_in": 50, "fade_out": 50}]));
    assert_eq!((t.items[1].volume, t.items[1].fade_in, t.items[1].fade_out), (2.0, 50, 10));

    // the copy had fewer pictures than the file said
    let revision = t.revision;
    t.measured("m2", 58);
    assert_eq!((on(&t, Track::Main)[1].3, t.revision), (58, revision + 1));
    t.measured("m2", 59);
    assert_eq!(t.revision, revision + 1, "nothing that is shown changed");
}

#[test]
fn effects_follow_the_picture_and_music_stays() {
    let mut t = timeline();
    let add = |track: &str, start: u32| json!({"do": "add", "media": "m4", "track": track, "start": start});
    // one in each clip, one in the photo, and music
    run(&mut t, json!([add("effects", 30), add("effects", 110), add("effects", 170), add("music", 110)]));
    let starts = |t: &Timeline, track| on(t, track).iter().map(|part| part.1).collect::<Vec<_>>();
    run(&mut t, json!([{"do": "trim", "id": "i5", "from": 20, "length": 80}]));
    assert_eq!(starts(&t, Track::Effects), [10, 90, 150], "the same picture as before");
    run(&mut t, json!([{"do": "move", "id": "i6", "index": 0}]));
    assert_eq!(starts(&t, Track::Effects), [70, 10, 150]);
    run(&mut t, json!([{"do": "delete", "ids": ["i6"]}]));
    assert_eq!(starts(&t, Track::Effects), [10, 0, 90], "its picture is gone, so it starts with the next");
    assert_eq!(starts(&t, Track::Music), [110]);
}

#[test]
fn a_sound_stays_in_place_when_its_start_is_trimmed() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "add", "media": "m4", "track": "music", "start": 10}]));
    let id = t.items.last().unwrap().id.clone();
    run(&mut t, json!([{"do": "trim", "id": id, "from": 15, "length": 35}]));
    assert_eq!(on(&t, Track::Music), [part("beep", 25, 15, 35)]);
    run(&mut t, json!([{"do": "trim", "id": id, "from": 0, "length": 50}]));
    assert_eq!(on(&t, Track::Music), [part("beep", 10, 0, 50)]);
    // moved to the start, its hidden beginning would be before the video
    run(&mut t, json!([{"do": "trim", "id": id, "from": 20, "length": 30}, {"do": "move", "id": id, "start": 5}]));
    run(&mut t, json!([{"do": "trim", "id": id, "from": 0, "length": 50}]));
    assert_eq!(on(&t, Track::Music), [part("beep", 0, 15, 35)]);
    run(&mut t, json!([{"do": "move", "id": id, "track": "effects"}, {"do": "duplicate", "ids": [id]}]));
    assert_eq!(on(&t, Track::Effects), [part("beep", 0, 15, 35), part("beep", 35, 15, 35)]);
    let wrong = commands(json!([{"do": "move", "id": id, "track": "main"}]));
    assert_eq!(t.apply(&wrong, None), Err(Refused::WrongTrack));
    let wrong = commands(json!([{"do": "add", "media": "m1", "track": "music"}]));
    assert_eq!(t.apply(&wrong, None), Err(Refused::WrongTrack));
}

#[test]
fn a_video_is_four_hours_at_most() {
    let mut timeline = Timeline::default();
    let hour = Media { kind: Kind::Video, name: "long.mov".into(), frames: 1800 * 30, ..Media::default() };
    let id = timeline.add_media(hour);
    let add = commands(json!([{"do": "add", "media": id}]));
    for _ in 0..8 {
        timeline.apply(&add, None).unwrap();
    }
    let full = timeline.clone();
    assert_eq!(timeline.apply(&add, None), Err(Refused::Full));
    assert_eq!(timeline, full);
}

#[test]
fn changes_are_made_together_or_not_at_all() {
    let mut t = timeline();
    let before = t.clone();
    let list = commands(json!([{"do": "delete", "ids": ["i5"]}, {"do": "split", "id": "i5", "at": 50}]));
    assert_eq!(t.apply(&list, None), Err(Refused::NoItem));
    assert_eq!(t, before);
    let list = commands(json!([{"do": "delete", "ids": ["i5"]}]));
    assert_eq!(t.apply(&list, Some(before.revision - 1)), Err(Refused::Outdated));
    t.apply(&list, Some(before.revision)).unwrap();
    assert_eq!(t.revision, before.revision + 1);
}

#[test]
fn every_change_can_be_taken_back() {
    let (mut t, mut history) = (timeline(), History::default());
    let start = t.items.clone();
    for list in [json!([{"do": "delete", "ids": ["i5"]}]), json!([{"do": "duplicate", "ids": ["i6"]}])] {
        let before = t.items.clone();
        run(&mut t, list);
        history.keep(before);
    }
    let end = t.items.clone();
    assert!(history.undo(&mut t) && history.undo(&mut t) && !history.undo(&mut t));
    assert_eq!((&t.items, history.counts()), (&start, (0, 2)));
    assert!(history.redo(&mut t) && history.redo(&mut t) && !history.redo(&mut t));
    assert_eq!(t.items, end);
    history.undo(&mut t);
    history.keep(t.items.clone());
    assert_eq!(history.counts().1, 0, "a new change ends what could be made again");
    // ids are never used twice
    let ids: std::collections::BTreeSet<_> = end.iter().map(|item| &item.id).collect();
    assert_eq!(ids.len(), end.len());
}

#[test]
fn fields_of_a_newer_version_are_kept() {
    let saved = json!({"revision": 3, "media": [{"id": "m1", "clip": "a", "frames": 90, "stabilized": true}],
        "items": [{"id": "i2", "media": "m1", "length": 60, "speed": 2.0}], "next": 2, "captions": {"on": true}});
    let mut t: Timeline = serde_json::from_value(saved).unwrap();
    run(&mut t, json!([{"do": "split", "id": "i2", "at": 30}]));
    let saved = serde_json::to_value(&t).unwrap();
    assert_eq!((&saved["captions"]["on"], &saved["media"][0]["stabilized"]), (&json!(true), &json!(true)));
    assert_eq!((&saved["items"][0]["speed"], &saved["items"][1]["speed"]), (&json!(2.0), &json!(2.0)));
}

#[test]
fn text_is_written_changed_and_moves_with_the_picture() {
    let mut t = timeline();
    let first = t.placed()[0].item.clone();
    let add = json!([{"do": "add_text", "words": " Chào buổi sáng\n", "start": first.length + 10, "style": "label", "y": 0.2, "size": 9000}]);
    t.apply(&commands(add), None).unwrap();
    let id = t.items.last().unwrap().id.clone();
    let find = |t: &Timeline| t.items.iter().find(|item| item.id == id).unwrap().clone();
    let item = find(&t);
    let text = item.text.clone().unwrap();
    assert_eq!((item.track, item.start, item.length, item.x, item.y), (Track::Layer, first.length + 10, 90, 0.5, 0.2));
    assert_eq!((text.words.as_str(), text.size), ("Chào buổi sáng", 600.0));
    assert!(text.background.is_some() && text.outline.is_none());

    // null takes the box away, what is not named stays
    let change = json!([{"do": "set", "ids": [id], "background": null, "outline": "#0a0B0c", "x": 7}]);
    t.apply(&commands(change), None).unwrap();
    let item = find(&t);
    let text = item.text.clone().unwrap();
    assert_eq!((text.background, text.outline, item.x), (None, Some(Color([10, 11, 12])), 1.0));
    assert_eq!(text.words, "Chào buổi sáng");

    // its first picture can be pulled to both sides, and it goes along when the picture moves
    t.apply(&commands(json!([{"do": "trim", "id": id, "length": 30, "start": first.length + 5}])), None).unwrap();
    assert_eq!((find(&t).start, find(&t).length), (first.length + 5, 30));
    let seen = |t: &Timeline, at| t.writings_at(at).len();
    assert_eq!([4, 5, 34, 35].map(|at| seen(&t, first.length + at)), [0, 1, 1, 0]);
    t.apply(&commands(json!([{"do": "delete", "ids": [first.id]}])), None).unwrap();
    assert_eq!(find(&t).start, 5);

    let both = json!([{"do": "split", "id": id, "at": 15}, {"do": "duplicate", "ids": [id]}]);
    t.apply(&commands(both), None).unwrap();
    let all: Vec<_> = t.items.iter().filter(|x| x.track == Track::Layer).map(|x| (x.start, x.length)).collect();
    assert_eq!(all, [(5, 10), (15, 10), (15, 20)]);

    let read: Timeline = serde_json::from_value(serde_json::to_value(&t).unwrap()).unwrap();
    assert_eq!(read, t);
}

#[test]
fn what_makes_no_sense_for_text_is_refused() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "add", "media": "m4"}]));
    let sound = t.items.iter().find(|item| item.track != Track::Main).unwrap().id.clone();
    let picture = t.items[0].id.clone();
    t.apply(&commands(json!([{"do": "add_text", "words": "Hello"}])), None).unwrap();
    let id = t.items.last().unwrap().id.clone();
    let mut refused = |list| t.apply(&commands(list), None).unwrap_err();
    assert_eq!(refused(json!([{"do": "add_text", "words": " \n "}])), Refused::NoWords);
    assert_eq!(refused(json!([{"do": "add_text"}])), Refused::NoWords);
    assert_eq!(refused(json!([{"do": "set", "ids": [id], "words": ""}])), Refused::NoWords);
    assert_eq!(refused(json!([{"do": "set", "ids": [picture], "size": 40}])), Refused::NoText);
    assert_eq!(refused(json!([{"do": "move", "id": id, "track": "music"}])), Refused::WrongTrack);
    assert_eq!(refused(json!([{"do": "move", "id": sound, "track": "text"}])), Refused::WrongTrack);
    let wrong = json!({"do": "set", "ids": [id], "color": "red"});
    assert!(serde_json::from_value::<Command>(wrong).is_err());
}

#[test]
fn videos_without_text_are_written_as_before() {
    let written = serde_json::to_value(timeline().items).unwrap();
    for item in written.as_array().unwrap() {
        assert!(["x", "y", "text", "steps_back"].iter().all(|field| item.get(field).is_none()));
    }
}

#[test]
fn shadow_and_spacing_stay_within_what_can_be_drawn() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "add_text", "words": "Hello"}]));
    let id = t.items.last().unwrap().id.clone();
    let written = serde_json::to_value(&t.items.last().unwrap().text).unwrap();
    assert!(["shadow", "spacing", "leading"].iter().all(|field| written.get(field).is_none()));
    let mut set = |look: serde_json::Value| {
        let mut command = json!({"do": "set", "ids": [id]});
        command.as_object_mut().unwrap().extend(look.as_object().unwrap().clone());
        run(&mut t, json!([command]));
        let text = t.items.last().unwrap().text.clone().unwrap();
        (text.shadow.is_some(), text.spacing, text.leading)
    };
    assert_eq!(set(json!({"shadow": "#141312", "spacing": 0.1, "leading": 1.5})), (true, 0.1, 1.5));
    assert_eq!(set(json!({"spacing": 9, "leading": 0})), (true, 0.5, 0.7));
    // a look to start from has no shadow, and the room stays
    assert_eq!(set(json!({"style": "poster"})), (false, 0.5, 0.7));
    assert_eq!(set(json!({"shadow": "#141312"})), (true, 0.5, 0.7));
    assert_eq!(set(json!({"shadow": null, "spacing": 0, "leading": 1})), (false, 0.0, 1.0));
}

#[test]
fn a_sound_can_step_back() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "add", "media": "m4"}]));
    let id = t.items.iter().find(|item| item.track != Track::Main).unwrap().id.clone();
    run(&mut t, json!([{"do": "set", "ids": [id], "steps_back": true}]));
    run(&mut t, json!([{"do": "split", "id": id, "at": 30}]));
    let both: Vec<_> = t.items.iter().filter(|item| item.steps_back).collect();
    assert_eq!(both.len(), 2, "both halves stay as they were");
}
