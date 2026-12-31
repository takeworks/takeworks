//! Many changes one after the other, in any order: whatever a hand does, the timeline stays one that can be shown.

use serde_json::{Value, json};
use takeworks_timeline::{Click, Command, History, Item, Kind, Media, Timeline, Track};

/// Always the same numbers for the same start.
struct Dice(u64);

impl Dice {
    fn below(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        u32::try_from((self.0 >> 33) % u64::from(most.max(1))).unwrap()
    }

    fn of<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(u32::try_from(all.len()).unwrap()) as usize].clone()
    }
}

fn start() -> Timeline {
    let mut timeline = Timeline::default();
    let files = [
        ("a", Kind::Video, 300, true),
        ("b", Kind::Video, 3, true),
        ("c", Kind::Video, 45, false),
        ("p", Kind::Image, 0, false),
        ("s", Kind::Audio, 200, true),
        ("page", Kind::Scene, 90, true),
    ];
    for (clip, kind, frames, sound) in files {
        // one of them is a recording of a screen
        let clicks = if clip == "a" { 12 } else { 0 };
        let clicks = (0..clicks).map(|i| Click { at: i * i * 2, x: 0.08 * f64::from(i), y: 0.9 });
        timeline.add_media(Media {
            clip: clip.into(),
            footage: clip.into(),
            kind,
            frames,
            sound,
            width: 1920,
            height: 1080,
            clicks: clicks.collect(),
            ..Media::default()
        });
    }
    timeline
}

fn one(dice: &mut Dice, timeline: &Timeline) -> Value {
    let ids: Vec<String> = timeline.items.iter().map(|item| item.id.clone()).collect();
    let end = timeline.frames() + 20;
    let kind = if ids.is_empty() { dice.below(4) } else { dice.below(28) };
    let id = if ids.is_empty() { String::new() } else { dice.of(&ids) };
    let some = [id.clone(), if ids.is_empty() { String::new() } else { dice.of(&ids) }];
    let place = dice.below(end);
    let media = format!("m{}", 1 + dice.below(6));
    match kind {
        0 | 1 => json!({"do": "add", "media": media, "index": dice.below(5)}),
        2 => json!({"do": "add", "media": media, "track": "layer", "start": place, "new_row": dice.below(2) == 0}),
        3 => json!({"do": "add_text", "start": place, "length": 1 + dice.below(90), "words": "Hello there"}),
        4 => json!({"do": "add_shape", "figure": "rectangle", "start": place}),
        5 | 6 => json!({"do": "split", "id": id, "at": place}),
        7 | 8 => json!({"do": "trim", "id": id, "from": dice.below(200), "length": dice.below(200)}),
        9 => json!({"do": "trim", "id": id, "from": 0, "length": dice.below(99), "start": place}),
        10 | 11 => json!({"do": "move", "id": id, "index": dice.below(6)}),
        12 => json!({"do": "move", "id": id, "start": place, "new_row": dice.below(3) == 0}),
        13 => json!({"do": "move", "id": id, "track": dice.of(&["main", "layer", "music", "effects"]), "start": place}),
        14 => json!({"do": "speed", "ids": some, "speed": dice.of(&[0.25, 0.5, 1.0, 1.37, 2.0, 4.0])}),
        15 | 16 => {
            json!({"do": "transition", "ids": [id], "way": dice.of(&["fade", "slide", "zoom", "black", "cut"]), "length": dice.below(70)})
        }
        17 => json!({"do": "delete", "ids": [id]}),
        18 => json!({"do": "duplicate", "ids": some}),
        19 | 20 => json!({"do": "key", "id": id, "at": place, "x": 0.2, "scale": 1.5, "opacity": 0.5}),
        21 => json!({"do": "animate", "ids": [id], "motion": dice.of(&["zoom_in", "pan_left", "pop_in", "fade_out"])}),
        22 => json!({"do": "move_key", "id": id, "at": place, "to": dice.below(end)}),
        23..=25 => {
            let strength = dice.of(&[json!("weak"), json!("medium"), json!("strong"), json!(null)]);
            json!({"do": "follow_clicks", "ids": [id], "strength": strength, "replace": dice.below(3) == 0, "frame": dice.of(&[[1080, 1920], [1920, 1080]])})
        }
        26 => json!({"do": "set", "ids": [id], "crop": {"left": 0.3, "bottom": 0.1}, "mirror_x": dice.below(2) == 0}),
        _ => json!({"do": "set", "ids": [id], "volume": 0.5, "fade_in": dice.below(200), "fade_out": dice.below(200)}),
    }
}

fn check(timeline: &Timeline, what: &str) {
    let placed = timeline.placed();
    let captions = timeline.items.iter().filter(|item| item.track == Track::Captions).count();
    assert_eq!(placed.len() + captions, timeline.items.len(), "every item has its file: {what}");
    for part in &placed {
        let Item { from, length, fade_in, fade_out, .. } = *part.item;
        assert!(length > 0 && fade_in + fade_out <= length, "{what}");
        if part.media.frames > 0 && !part.media.is_scene() {
            assert!(from + length <= part.item.frames_of(part.media), "more than the file has: {what}");
        }
        for picture in [0, length / 2, length - 1] {
            let pose = part.item.pose(part.media, picture);
            assert!([pose.x, pose.y, pose.scale, pose.rotation, pose.opacity].iter().all(|v| v.is_finite()), "{what}");
        }
    }
    for part in placed.iter().filter(|part| part.item.follows.is_some_and(|follow| !follow.by_hand)) {
        let (item, frame) = (part.item, part.item.follows.unwrap().frame);
        let (wide, tall) =
            (1920.0 * (1.0 - item.crop.left - item.crop.right), 1080.0 * (1.0 - item.crop.top - item.crop.bottom));
        let by = (f64::from(frame.0) / wide).min(f64::from(frame.1) / tall);
        for pose in part.poses() {
            let free = |side: f64, frame: u32, place: f64| {
                (side * by * pose.scale - f64::from(frame)) / 2.0 - (place - 0.5).abs() * f64::from(frame)
            };
            // sides are drawn with even pixels, and a clip without the shape of the frame may lose some
            let least = free(wide, frame.0, pose.x).min(free(tall, frame.1, pose.y));
            assert!(least > -3.0 * pose.scale, "an edge is seen, {least}: {what} {pose:?}");
        }
    }
    // no two layers of one row at the same time
    for (i, a) in placed.iter().enumerate().filter(|(_, a)| a.item.track == Track::Layer) {
        for b in placed[i + 1..].iter().filter(|b| b.item.track == Track::Layer && b.item.row == a.item.row) {
            assert!(a.end() <= b.start || b.end() <= a.start, "two layers at one place: {what}");
        }
    }
    let mut last = 0;
    for crossing in timeline.crossings() {
        assert!(last <= crossing.start() && crossing.end() <= crossing.second.end(), "{what}");
        assert!(crossing.poses().iter().all(|side| side.len() as u32 == crossing.end() - crossing.start()), "{what}");
        last = crossing.end();
    }
    let stored: Timeline = serde_json::from_str(&serde_json::to_string(timeline).unwrap()).unwrap();
    assert_eq!(stored, *timeline, "opened again it is the same: {what}");
}

#[test]
fn nothing_a_hand_does_breaks_the_timeline() {
    for seed in 0..400 {
        let mut dice = Dice(seed * 7919 + 1);
        let (mut timeline, mut history) = (start(), History::default());
        let mut states = vec![timeline.items.clone()];
        let mut said = Vec::new();
        for _ in 0..60 {
            let command = one(&mut dice, &timeline);
            let commands: Vec<Command> = vec![serde_json::from_value(command.clone()).expect("a known command")];
            let before = timeline.items.clone();
            let answer = timeline.apply(&commands, None);
            said.push(command.to_string());
            let what = format!("seed {seed}: {}", said.join("\n"));
            if answer.is_err() {
                assert_eq!(timeline.items, before, "refused, but changed: {what}");
                said.pop();
                continue;
            }
            check(&timeline, &what);
            if timeline.items != before {
                history.keep(before);
                states.push(timeline.items.clone());
            }
        }
        for expected in states.iter().rev().skip(1) {
            assert!(history.undo(&mut timeline));
            assert_eq!(timeline.items, *expected, "undo, seed {seed}");
        }
        for expected in &states[1..] {
            assert!(history.redo(&mut timeline));
            assert_eq!(timeline.items, *expected, "redo, seed {seed}");
        }
    }
}
