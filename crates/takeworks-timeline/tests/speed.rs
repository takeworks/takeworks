//! Clips and sounds that are played faster or slower.

use serde_json::json;
use takeworks_timeline::{CaptionLook, Item, Kind, Media, Refused, Speed, Timeline, Track, Word};

/// A clip of 100 pictures, one of 60, a photo, a sound of 50 and a scene.
fn timeline() -> Timeline {
    let mut timeline = Timeline::default();
    let files = [
        ("a", Kind::Video, 100),
        ("b", Kind::Video, 60),
        ("photo", Kind::Image, 0),
        ("beep", Kind::Audio, 50),
        ("scene", Kind::Scene, 80),
    ];
    for (clip, kind, frames) in files {
        let sound = kind != Kind::Image;
        let footage = clip.to_owned();
        timeline.add_media(Media { clip: clip.into(), footage, kind, frames, sound, ..Media::default() });
    }
    run(&mut timeline, json!([{"do": "add", "media": "m1"}, {"do": "add", "media": "m2"}]));
    timeline
}

fn run(timeline: &mut Timeline, list: serde_json::Value) {
    timeline.apply(&serde_json::from_value::<Vec<_>>(list).unwrap(), None).unwrap();
}

fn refused(timeline: &mut Timeline, list: serde_json::Value) -> Refused {
    timeline.apply(&serde_json::from_value::<Vec<_>>(list).unwrap(), None).unwrap_err()
}

/// Start, first picture and length of an item.
fn at(timeline: &Timeline, id: &str) -> (u32, u32, u32) {
    let placed = timeline.placed();
    let part = placed.iter().find(|part| part.item.id == id).unwrap();
    (part.start, part.item.from, part.item.length)
}

/// The pictures of its file that an item shows, one after the other.
fn shown(timeline: &Timeline, id: &str) -> Vec<u32> {
    let placed = timeline.placed();
    let part = placed.iter().find(|part| part.item.id == id).unwrap();
    (0..part.item.length).map(|at| part.picture(at)).collect()
}

#[test]
fn a_clip_gets_as_long_as_its_speed_makes_it() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 2}]));
    assert_eq!((at(&t, "i6"), at(&t, "i7")), ((0, 0, 50), (50, 0, 60)));
    assert_eq!(shown(&t, "i6"), (0..50).map(|n| n * 2).collect::<Vec<_>>());
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 0.5}]));
    assert_eq!((at(&t, "i6"), at(&t, "i7")), ((0, 0, 200), (200, 0, 60)));
    assert_eq!(shown(&t, "i6")[..5], [0, 0, 1, 1, 2]);
    // back to where it was, whatever was tried
    for speed in [4.0, 0.37, 1.33, 3.0, 1.0] {
        run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": speed}]));
        assert!(shown(&t, "i6").iter().all(|picture| *picture < 100), "{speed}");
    }
    assert_eq!(at(&t, "i6"), (0, 0, 100));
    // what nobody could follow becomes the nearest there is
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 90}]));
    assert_eq!((t.items[0].speed, at(&t, "i6")), (Speed::FASTEST, (0, 0, 25)));
}

#[test]
fn it_is_one_step_and_old_files_do_not_know_it() {
    let mut t = timeline();
    let told = serde_json::to_string(&t).unwrap();
    assert!(!told.contains("speed"));
    let revision = t.revision;
    run(&mut t, json!([{"do": "speed", "ids": ["i6", "i7"], "speed": 1.5}]));
    assert_eq!(t.revision, revision + 1);
    let told = serde_json::to_string(&t).unwrap();
    assert!(told.contains("\"speed\":1.5"));
    assert_eq!(serde_json::from_str::<Timeline>(&told).unwrap(), t);
    // nothing happens when it is that fast already
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 1.5}]));
    assert_eq!(t.revision, revision + 1);
}

#[test]
fn cuts_are_exact_at_every_speed() {
    for speed in [0.25, 0.4, 1.37, 2.0, 3.3] {
        let mut t = timeline();
        run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": speed}]));
        let (whole, (_, _, length)) = (shown(&t, "i6"), at(&t, "i6"));
        run(&mut t, json!([{"do": "split", "id": "i6", "at": 11}]));
        assert_eq!([shown(&t, "i6"), shown(&t, "i8")].concat(), whole, "{speed}");
        // an edge can be pulled out to the ends of the file and no further
        run(&mut t, json!([{"do": "trim", "id": "i8", "from": 0, "length": 9999}]));
        assert_eq!(at(&t, "i8"), (11, 0, length));
    }
}

#[test]
fn what_lies_over_a_clip_goes_along() {
    let mut t = timeline();
    run(
        &mut t,
        json!([
            {"do": "add_text", "words": "Good morning", "start": 20, "length": 60},
            {"do": "animate", "ids": ["i8"], "motion": "zoom_in"},
            {"do": "add_text", "words": "to the next one", "start": 90, "length": 40},
            {"do": "add", "media": "m4", "start": 40},
            {"do": "add", "media": "m4", "start": 130},
            {"do": "key", "id": "i6", "at": 10, "scale": 1},
            {"do": "key", "id": "i6", "at": 70, "scale": 2},
        ]),
    );
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 2}]));
    // the words last as long as before, measured on the clip. Those that go on over the next one keep their length
    assert_eq!((at(&t, "i8"), at(&t, "i9")), ((10, 0, 30), (45, 0, 40)));
    assert_eq!((at(&t, "i10"), at(&t, "i11")), ((20, 0, 50), (80, 0, 50)));
    let places = |id: &str| {
        let placed = t.placed();
        let part = placed.iter().find(|part| part.item.id == id).unwrap().to_owned();
        part.item.keyed(part.media).iter().map(|(at, ..)| part.start + at).collect::<Vec<_>>()
    };
    assert_eq!(places("i6"), [5, 35]);
    assert_eq!(places("i8")[0], 10);
    assert!(places("i8")[1] >= 38);
}

#[test]
fn a_sound_stays_where_it_starts() {
    let mut t = timeline();
    run(
        &mut t,
        json!([{"do": "add", "media": "m4", "start": 30}, {"do": "trim", "id": "i8", "from": 10, "length": 30}]),
    );
    assert_eq!(at(&t, "i8"), (40, 10, 30));
    run(&mut t, json!([{"do": "speed", "ids": ["i8"], "speed": 0.5}]));
    assert_eq!(at(&t, "i8"), (40, 20, 60));
}

#[test]
fn captions_stay_with_the_words() {
    let mut t = timeline();
    let word = |(i, word): (u32, &str)| Word { text: word.into(), start: 40 + i * 10, end: 49 + i * 10 };
    let words: Vec<Word> = (0..).zip("Ice floats on water".split(' ')).map(word).collect();
    let look = CaptionLook::Spoken;
    t.caption("m1", vec![Item::of_words(&words, 80, &look.text(""), look.pace())]);
    let seen = |t: &Timeline| {
        let all = t.captions();
        all.iter().map(|line| (line.text().to_owned(), line.start, line.end, line.from)).collect::<Vec<_>>()
    };
    let steps = |t: &Timeline| t.writings().iter().map(|writing| writing.start).collect::<Vec<_>>();
    assert_eq!(seen(&t), [("Ice floats on water".to_owned(), 40, 80, 40)]);
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 2}]));
    assert_eq!(seen(&t), [("Ice floats on water".to_owned(), 20, 40, 40)]);
    assert_eq!(steps(&t), [20, 25, 30, 35]);
    // a cut in the clip is no cut in the caption, and what is cut off is not shown
    run(&mut t, json!([{"do": "split", "id": "i6", "at": 28}]));
    assert_eq!(seen(&t).len(), 1);
    run(&mut t, json!([{"do": "delete", "ids": ["i6"]}]));
    assert_eq!(seen(&t), [("on water".to_owned(), 0, 12, 56)]);
    // two halves at different speeds each show their own words
    let mut t = timeline();
    t.caption("m1", vec![Item::of_words(&words, 80, &look.text(""), look.pace())]);
    run(&mut t, json!([{"do": "split", "id": "i6", "at": 60}, {"do": "speed", "ids": ["i6"], "speed": 0.5}]));
    let all = seen(&t);
    assert_eq!(all[0], ("Ice floats".to_owned(), 80, 120, 40));
    assert_eq!((all[1].0.as_str(), all[1].1, all[1].2), ("on water", 120, 140));
    // a caption that is moved, and one that is written there, mean the pictures of the video
    let id = t.items.iter().find(|item| item.track == Track::Captions).unwrap().id.clone();
    run(&mut t, json!([{"do": "move", "id": id, "start": 60}]));
    assert_eq!((seen(&t)[0].1, seen(&t)[0].3), (60, 30));
    run(
        &mut t,
        json!([{"do": "delete", "ids": [id]}, {"do": "add_caption", "start": 20, "length": 40, "words": "Hello"}]),
    );
    assert_eq!(seen(&t), [("Hello".to_owned(), 20, 60, 10)]);
}

#[test]
fn only_clips_and_sounds_have_a_speed() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "add", "media": "m3"}, {"do": "add", "media": "m5"}, {"do": "add_text", "words": "Hi"}]));
    let mut speed = |id: &str| refused(&mut t, json!([{"do": "speed", "ids": [id], "speed": 2}]));
    assert_eq!([speed("i8"), speed("i9"), speed("i10")], [Refused::NoSpeed, Refused::DrawnScene, Refused::NoSpeed]);
    run(&mut t, json!([{"do": "row", "track": "main", "locked": true}]));
    assert_eq!(refused(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 2}])), Refused::Locked);
}

#[test]
fn a_file_that_turns_out_shorter_ends_earlier() {
    let mut t = timeline();
    run(&mut t, json!([{"do": "speed", "ids": ["i6"], "speed": 0.5}]));
    t.measured("m1", 90);
    assert_eq!(at(&t, "i6"), (0, 0, 180));
}
