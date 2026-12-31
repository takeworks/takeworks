//! The zoom that follows clicks: where it goes, that no edge is ever seen, and what a hand changed.

use serde_json::{Value, json};
use takeworks_timeline::{
    Click, Fit, History, Kind, Media, Pose, Property, Refused, Strength, Timeline, View, follow_clicks,
};

const WIDE: (u32, u32) = (1920, 1080);
const UPRIGHT: (u32, u32) = (1080, 1920);

fn click(second: f64, x: f64, y: f64) -> Click {
    Click { at: (second * 30.0) as u32, x, y }
}

/// A recording of 20 seconds with two places, the second one clicked twice.
fn recording() -> Timeline {
    let mut timeline = Timeline::default();
    let clicks = vec![click(3.0, 0.2, 0.3), click(10.0, 0.9, 0.8), click(11.0, 0.88, 0.75)];
    let media = Media {
        clip: "a".into(),
        kind: Kind::Video,
        frames: 600,
        width: 1920,
        height: 1080,
        clicks,
        ..Media::default()
    };
    let other = Media { clip: "b".into(), kind: Kind::Video, frames: 100, ..Media::default() };
    let (media, other) = (timeline.add_media(media), timeline.add_media(other));
    run(&mut timeline, json!([{"do": "add", "media": media}, {"do": "add", "media": other}])).unwrap();
    timeline
}

fn run(timeline: &mut Timeline, commands: Value) -> Result<(), Refused> {
    timeline.apply(&serde_json::from_value::<Vec<_>>(commands).unwrap(), None)
}

fn follow(timeline: &mut Timeline, strength: Value, frame: (u32, u32)) -> Result<(), Refused> {
    let id = timeline.items[0].id.clone();
    run(timeline, json!([{"do": "follow_clicks", "ids": [id], "strength": strength, "frame": frame}]))
}

fn poses(timeline: &Timeline) -> Vec<Pose> {
    timeline.placed()[0].poses()
}

/// The place of the recording that is in the middle of the frame. `size`: how large it is in parts of the frame.
fn middle(pose: &Pose, size: (f64, f64)) -> (f64, f64) {
    (0.5 - (pose.x - 0.5) / (size.0 * pose.scale), 0.5 - (pose.y - 0.5) / (size.1 * pose.scale))
}

/// How large a recording of 16:9 is when all of it is seen.
fn size(frame: (u32, u32)) -> (f64, f64) {
    if frame == WIDE { (1.0, 1.0) } else { (1.0, 608.0 / 1920.0) }
}

fn assert_covered(poses: &[Pose], size: (f64, f64), what: &str) {
    for (i, pose) in poses.iter().enumerate() {
        let free = |place: f64, size: f64| (size * pose.scale - 1.0) / 2.0 - (place - 0.5).abs();
        let least = free(pose.x, size.0).min(free(pose.y, size.1));
        assert!(least > -1e-6, "{what}: an edge is seen at picture {i}: {pose:?}");
    }
}

#[test]
fn it_comes_closer_before_a_click_and_goes_back_after() {
    let mut timeline = recording();
    follow(&mut timeline, json!("medium"), WIDE).unwrap();
    let poses = poses(&timeline);
    let scale = |second: f64| poses[(second * 30.0) as usize].scale;
    assert_eq!((scale(0.0), scale(2.5), scale(3.3), scale(4.0)), (1.0, 1.0, 1.8, 1.8));
    assert!(scale(3.0) > 1.5, "at the click it is nearly there");
    assert_eq!((scale(5.1), scale(9.5), scale(10.4), scale(12.0), scale(19.9)), (1.0, 1.0, 1.8, 1.8, 1.0));
    let seen = middle(&poses[110], (1.0, 1.0));
    assert!((seen.0 - 0.5 / 1.8).abs() < 1e-9 && (seen.1 - 0.3).abs() < 1e-3, "as near as the edge allows: {seen:?}");
    assert_covered(&poses, (1.0, 1.0), "wide");
    assert_eq!(timeline.items[0].fit, Fit::Fill, "it has the shape of the frame");
}

#[test]
fn an_upright_video_goes_sideways_and_fills_its_height() {
    for strength in ["weak", "medium", "strong"] {
        let mut timeline = recording();
        follow(&mut timeline, json!(strength), UPRIGHT).unwrap();
        assert_eq!(timeline.items[0].fit, Fit::Fit);
        let poses = poses(&timeline);
        assert_covered(&poses, size(UPRIGHT), strength);
        let (first, second) = (middle(&poses[110], size(UPRIGHT)), middle(&poses[330], size(UPRIGHT)));
        assert!((first.0 - 0.2).abs() < 0.02 && (second.0 - 0.89).abs() < 0.03, "{strength}: {first:?} {second:?}");
        assert_eq!(middle(&poses[0], size(UPRIGHT)), (0.5, 0.5));
    }
}

#[test]
fn clicks_soon_after_each_other_are_gone_to_directly() {
    let clicks = [click(2.0, 0.1, 0.1), click(4.0, 0.9, 0.9), click(4.3, 0.1, 0.9)];
    let (whole, points) = follow_clicks(&clicks, 900, (1.0, 1.0), Strength::Medium);
    let scales: Vec<f64> = points.iter().map(|(_, view)| view.scale).collect();
    // both of the last ones are seen at once, so that place cannot be shown as closely
    assert_eq!(scales.len(), 6);
    assert_eq!((scales[1], scales[2]), (1.8, 1.8), "it does not go back in between");
    assert!(scales[3] < 1.3 && scales[3] >= 1.0 && scales[5] == whole.scale, "{scales:?}");
    let none: (View, Vec<_>) = follow_clicks(&[], 900, (1.0, 1.0), Strength::Medium);
    assert!(none.1.is_empty() && none.0.scale == 1.0);
    // no half way back at the end
    let (_, points) = follow_clicks(&clicks[..1], 110, (1.0, 1.0), Strength::Weak);
    assert_eq!(points.len(), 2);
}

#[test]
fn half_an_hour_of_clicks_stays_within_the_most_points() {
    let clicks: Vec<Click> = (0..9000)
        .map(|i| Click { at: i * 6, x: f64::from(i * 37 % 100) / 99.0, y: f64::from(i / 9 * 61 % 100) / 99.0 })
        .collect();
    let far: Vec<Click> = clicks.iter().step_by(12).copied().collect();
    for clicks in [clicks, far] {
        let (_, points) = follow_clicks(&clicks, 54_000, (1.0, 608.0 / 1920.0), Strength::Strong);
        assert!((2..=300).contains(&points.len()), "{}", points.len());
        assert!(points.windows(2).all(|pair| pair[0].0 < pair[1].0), "in order");
    }
}

#[test]
fn it_is_one_step_and_goes_away_again() {
    let mut timeline = recording();
    let (before, mut history) = (timeline.items.clone(), History::default());
    follow(&mut timeline, json!("strong"), UPRIGHT).unwrap();
    history.keep(before.clone());
    let after = timeline.items.clone();
    assert!(history.undo(&mut timeline) && timeline.items == before);
    assert!(history.redo(&mut timeline) && timeline.items == after);
    // another strength needs no question, and off is as it was
    follow(&mut timeline, json!("weak"), UPRIGHT).unwrap();
    follow(&mut timeline, json!(null), UPRIGHT).unwrap();
    assert_eq!(timeline.items, before);
    // so is taking all movement away, and what the panel calls back to usual
    let id = before[0].id.clone();
    for back in [
        json!([{"do": "animate", "ids": [id]}]),
        json!([{"do": "set", "ids": [id], "x": 0.5, "y": 0.5, "scale": 1}, {"do": "animate", "ids": [id]}]),
        json!([{"do": "set", "ids": [id], "fit": "fill"}]),
    ] {
        follow(&mut timeline, json!("medium"), UPRIGHT).unwrap();
        run(&mut timeline, back).unwrap();
        assert_eq!(timeline.items, before);
    }
}

#[test]
fn what_a_hand_changed_is_not_replaced_unasked() {
    let id = recording().items[0].id.clone();
    for change in [
        json!({"do": "key", "id": id, "at": 100, "scale": 3.0}),
        json!({"do": "move_key", "id": id, "at": 78, "to": 70}),
        json!({"do": "delete_key", "id": id, "at": 78}),
        json!({"do": "animate", "ids": [id], "motion": "zoom_in"}),
        json!({"do": "set", "ids": [id], "scale": 2.0}),
    ] {
        let mut timeline = recording();
        follow(&mut timeline, json!("medium"), WIDE).unwrap();
        run(&mut timeline, json!([change])).unwrap();
        let by_hand = timeline.items.clone();
        for strength in [json!("strong"), json!(null)] {
            assert_eq!(follow(&mut timeline, strength, WIDE), Err(Refused::PlacedByHand), "{change}");
        }
        assert_eq!(timeline.items, by_hand);
        run(&mut timeline, json!([{"do": "speed", "ids": [id], "speed": 2.0}])).unwrap();
        assert!(timeline.items[0].follows.unwrap().by_hand, "it stays the hand's");
        run(&mut timeline, json!([{"do": "follow_clicks", "ids": [id], "strength": "strong", "replace": true}]))
            .unwrap();
        assert!(!timeline.items[0].follows.unwrap().by_hand);
    }
    // a movement from before counts too, how clear it is does not
    let mut timeline = recording();
    run(&mut timeline, json!([{"do": "animate", "ids": [id], "motion": "pan_left"}])).unwrap();
    assert_eq!(follow(&mut timeline, json!("weak"), WIDE), Err(Refused::PlacedByHand));
    let mut timeline = recording();
    run(&mut timeline, json!([{"do": "animate", "ids": [id], "motion": "fade_in"}])).unwrap();
    follow(&mut timeline, json!("weak"), WIDE).unwrap();
    assert!(timeline.items[0].keys.contains_key(&Property::Opacity));
    run(&mut timeline, json!([{"do": "animate", "ids": [id], "motion": "fade_out"}])).unwrap();
    assert!(!timeline.items[0].follows.unwrap().by_hand);
}

#[test]
fn it_stays_with_the_picture_when_the_clip_is_changed() {
    let mut timeline = recording();
    follow(&mut timeline, json!("medium"), UPRIGHT).unwrap();
    let id = timeline.items[0].id.clone();
    let before = poses(&timeline);
    run(&mut timeline, json!([{"do": "split", "id": id, "at": 95}])).unwrap();
    let halves: Vec<Pose> = timeline.placed()[..2].iter().flat_map(takeworks_timeline::Placed::poses).collect();
    assert_eq!(halves, before);
    run(&mut timeline, json!([{"do": "trim", "id": id, "from": 60, "length": 35}])).unwrap();
    assert_eq!(poses(&timeline), before[60..95]);

    for change in [
        json!({"speed": 2.0, "do": "speed"}),
        json!({"do": "set", "crop": {"left": 0.1, "right": 0.05, "top": 0.2}}),
        json!({"do": "set", "mirror_x": true}),
    ] {
        let mut timeline = recording();
        follow(&mut timeline, json!("medium"), UPRIGHT).unwrap();
        let mut command = change.clone();
        command["ids"] = json!([id]);
        run(&mut timeline, json!([command])).unwrap();
        let item = &timeline.items[0];
        let (wide, tall) = (1920.0 * (1.0 - item.crop.left - item.crop.right), 1080.0 * (1.0 - item.crop.top));
        let size = (1.0, (1080.0 / wide * tall / 2.0_f64).round() * 2.0 / 1920.0);
        let poses = poses(&timeline);
        assert_covered(&poses, size, &change.to_string());
        // the first click is still in the middle a bit after it
        let at = item.speed.played(90) + 15;
        let x = (0.2 - item.crop.left) / (1.0 - item.crop.left - item.crop.right);
        let wanted = if item.mirror_x { 1.0 - x } else { x };
        let seen = middle(&poses[at as usize], size).0;
        assert!((seen - wanted).abs() < 0.11, "{change}: {seen} instead of {wanted}");
    }
}

#[test]
fn another_frame_shows_the_same_places() {
    let mut timeline = recording();
    follow(&mut timeline, json!("medium"), UPRIGHT).unwrap();
    let upright = timeline.items.clone();
    timeline.use_frame(WIDE);
    let mut fresh = recording();
    follow(&mut fresh, json!("medium"), WIDE).unwrap();
    assert_eq!(timeline.items, fresh.items);
    timeline.use_frame(UPRIGHT);
    assert_eq!(timeline.items, upright);

    // points a hand changed go along
    let id = timeline.items[0].id.clone();
    run(&mut timeline, json!([{"do": "move_key", "id": id, "at": 78, "to": 60}])).unwrap();
    timeline.use_frame(WIDE);
    let poses = poses(&timeline);
    assert_covered(&poses, (1.0, 1.0), "by hand");
    assert!((poses[110].scale - 1.8).abs() < 1e-9 && timeline.items[0].follows.unwrap().by_hand);
}

#[test]
fn only_a_recording_on_the_main_row_has_clicks() {
    let mut timeline = recording();
    let (recording, other) = (timeline.items[0].id.clone(), timeline.items[1].id.clone());
    let wish = |id: &str| json!([{"do": "follow_clicks", "ids": [id], "strength": "weak"}]);
    assert_eq!(run(&mut timeline, wish(&other)), Err(Refused::NoClicks));
    run(&mut timeline, wish(&recording)).unwrap();
    // over the others it is a small picture again
    run(&mut timeline, json!([{"do": "move", "id": recording, "track": "layer", "start": 0}])).unwrap();
    let layer = timeline.items.iter().find(|item| item.id == recording).unwrap();
    assert!(layer.follows.is_none() && layer.keys.is_empty() && layer.scale == 0.6 && layer.fit == Fit::Fit);
    assert_eq!(run(&mut timeline, wish(&recording)), Err(Refused::NoClicks));
    // what is stored is short, and an old video has none of it
    let stored = serde_json::to_value(&timeline).unwrap();
    assert_eq!(stored["media"][0]["clicks"][0], json!([90, 0.2, 0.3]));
    assert!(stored["media"][1].get("clicks").is_none() && stored["items"][0].get("follows").is_none());
}
