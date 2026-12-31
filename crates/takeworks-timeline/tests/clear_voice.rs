//! Clearer voice on the timeline: default off, validation, split, duplicate, undo/redo, and old videos.

use serde_json::{Value, json};
use takeworks_timeline::{ClearVoice, History, Kind, Media, Refused, Timeline};

fn run(timeline: &mut Timeline, commands: Value) {
    timeline.apply(&serde_json::from_value::<Vec<_>>(commands).unwrap(), None).unwrap();
}

fn refused(timeline: &mut Timeline, commands: Value) -> Refused {
    timeline.apply(&serde_json::from_value::<Vec<_>>(commands).unwrap(), None).unwrap_err()
}

fn setup() -> Timeline {
    let mut t = Timeline::default();
    let media = [
        Media {
            id: "m1".into(),
            kind: Kind::Video,
            clip: "talk".into(),
            footage: "f-1".into(),
            frames: 300,
            sound: true,
            ..Media::default()
        },
        Media {
            id: "m2".into(),
            kind: Kind::Audio,
            clip: "mic".into(),
            footage: "f-2".into(),
            frames: 300,
            sound: true,
            ..Media::default()
        },
        Media {
            id: "m3".into(),
            kind: Kind::Audio,
            clip: "song".into(),
            footage: "music:abc".into(),
            frames: 300,
            sound: true,
            ..Media::default()
        },
        Media {
            id: "m4".into(),
            kind: Kind::Audio,
            clip: "sfx".into(),
            footage: "sound:whoosh".into(),
            frames: 90,
            sound: true,
            ..Media::default()
        },
        Media {
            id: "m5".into(),
            kind: Kind::Scene,
            clip: "scene".into(),
            frames: 120,
            sound: true,
            ..Media::default()
        },
        Media {
            id: "m6".into(),
            kind: Kind::Video,
            clip: "mute".into(),
            footage: "f-3".into(),
            frames: 120,
            sound: false,
            ..Media::default()
        },
    ];
    for m in media {
        let id = t.add_media(m);
        run(&mut t, json!([{"do": "add", "media": id}]));
    }
    t
}

#[test]
fn clear_voice_defaults_off_and_validates_media_kind() {
    let mut t = setup();
    // Off by default and omitted from serialized JSON
    assert_eq!(t.items[0].clear_voice, ClearVoice::Off);
    let saved = serde_json::to_value(&t.items[0]).unwrap();
    assert!(saved.get("clear_voice").is_none());

    // Video clip with sound and own audio recording accept all strengths
    for (id, level, want) in [
        ("i2", "light", ClearVoice::Light),
        ("i2", "normal", ClearVoice::Normal),
        ("i2", "strong", ClearVoice::Strong),
        ("i2", "off", ClearVoice::Off),
        ("i4", "normal", ClearVoice::Normal),
    ] {
        run(&mut t, json!([{"do": "set", "ids": [id], "clear_voice": level}]));
        let item = t.items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(item.clear_voice, want);
    }

    // Songs, shipped effects, drawn scenes, and silent clips refuse enabling clear_voice
    for id in ["i6", "i8", "i10", "i12"] {
        assert_eq!(
            refused(&mut t, json!([{"do": "set", "ids": [id], "clear_voice": "normal"}])),
            Refused::NoVoice,
            "{id}"
        );
        // Turning off (e.g. from a mixed-selection reset) is always allowed
        run(&mut t, json!([{"do": "set", "ids": [id], "clear_voice": "off"}]));
    }
}

#[test]
fn split_duplicate_undo_and_old_videos_preserve_clear_voice() {
    // Old video JSON without clear_voice loads cleanly as Off
    let old: Timeline = serde_json::from_value(json!({
        "revision": 3,
        "media": [{"id": "m1", "kind": "video", "clip": "talk", "footage": "f-1", "frames": 300, "sound": true}],
        "items": [{"id": "i2", "track": "main", "media": "m1", "from": 0, "length": 180, "fit": "fill", "volume": 1.0, "muted": false, "fade_in": 0, "fade_out": 0}],
        "next": 2
    }))
    .unwrap();
    assert_eq!(old.items[0].clear_voice, ClearVoice::Off);

    let mut t = old;
    let mut history = History::default();
    let before = t.items.clone();
    run(&mut t, json!([{"do": "set", "ids": ["i2"], "clear_voice": "strong"}]));
    history.keep(before);
    assert_eq!(t.items[0].clear_voice, ClearVoice::Strong);

    // Split preserves clear_voice on both halves
    let before_split = t.items.clone();
    run(&mut t, json!([{"do": "split", "id": "i2", "at": 90}]));
    history.keep(before_split);
    assert_eq!(t.items.len(), 2);
    assert_eq!((t.items[0].clear_voice, t.items[1].clear_voice), (ClearVoice::Strong, ClearVoice::Strong));

    // Duplicate preserves clear_voice
    let before_dup = t.items.clone();
    run(&mut t, json!([{"do": "duplicate", "ids": ["i2"]}]));
    history.keep(before_dup);
    assert_eq!(t.items.len(), 3);
    assert!(t.items.iter().all(|item| item.clear_voice == ClearVoice::Strong));

    // Undo and redo restore cleanly
    assert!(history.undo(&mut t));
    assert_eq!(t.items.len(), 2);
    assert!(history.undo(&mut t));
    assert_eq!(t.items.len(), 1);
    assert_eq!(t.items[0].clear_voice, ClearVoice::Strong);
    assert!(history.undo(&mut t));
    assert_eq!(t.items[0].clear_voice, ClearVoice::Off);
    assert!(history.redo(&mut t));
    assert_eq!(t.items[0].clear_voice, ClearVoice::Strong);
}
