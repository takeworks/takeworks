//! Scenes an agent drew, arranged by hand.

use takeworks_timeline::{
    Command, Copy, History, Kind, Media, Page, PageLevels, PageScene, PageSound, Refused, Timeline, Track,
};

fn page(scenes: &[(&str, u32)]) -> Page {
    let mut first = 0;
    let scene = |(name, frames): &(&str, u32)| {
        let scene = PageScene { name: (*name).into(), first, frames: *frames };
        first += frames;
        scene
    };
    let scenes: Vec<_> = scenes.iter().map(scene).collect();
    Page { music: Some(scenes.iter().map(|scene| scene.frames).sum()), scenes }
}

/// Name, first picture in the video, first picture of the scene, length.
fn main_track(timeline: &Timeline) -> Vec<(&str, u32, u32, u32)> {
    let placed = timeline.placed().into_iter().filter(|part| part.item.track == Track::Main);
    placed.map(|part| (part.media.name.as_str(), part.start, part.item.from, part.item.length)).collect()
}

fn id(timeline: &Timeline, name: &str) -> String {
    timeline.placed().iter().find(|part| part.media.name == name).unwrap().item.id.clone()
}

fn change(timeline: &mut Timeline, history: &mut History, command: Command) {
    let before = timeline.items.clone();
    timeline.apply(&[command], None).unwrap();
    history.keep(before);
}

#[test]
fn a_page_is_as_drawn_until_something_is_cut() {
    let mut timeline = Timeline::of_page(&page(&[("Ice", 60), ("Glass", 90)]));
    let mut history = History::default();
    assert!(timeline.is_as_drawn());
    assert_eq!(main_track(&timeline), [("Ice", 0, 0, 60), ("Glass", 60, 0, 90)]);
    let ice = id(&timeline, "Ice");
    change(
        &mut timeline,
        &mut history,
        Command::Move { id: ice.clone(), index: Some(1), start: None, track: None, row: None, new_row: false },
    );
    assert!(!timeline.is_as_drawn());
    assert_eq!(main_track(&timeline), [("Glass", 0, 0, 90), ("Ice", 90, 0, 60)]);
    assert!(history.undo(&mut timeline) && timeline.is_as_drawn());
    let music = timeline.items.iter().find(|item| item.track == Track::Music).unwrap().id.clone();
    change(&mut timeline, &mut history, Command::Delete { ids: vec![music] });
    assert!(!timeline.is_as_drawn(), "music that was taken away is a change");
    assert!(!Timeline::default().is_as_drawn());
}

#[test]
fn a_longer_scene_holds_its_last_picture() {
    let mut timeline = Timeline::of_page(&page(&[("Ice", 60), ("Glass", 90)]));
    let ice = id(&timeline, "Ice");
    timeline.apply(&[Command::Trim { id: ice.clone(), from: 20, length: 100, start: None }], None).unwrap();
    let placed = timeline.placed();
    assert_eq!((placed[0].item.length, placed[0].moving()), (100, 40));
    // a cut in the part that is held shows the same picture on both sides
    timeline.apply(&[Command::Split { id: ice, at: 70 }], None).unwrap();
    let placed = timeline.placed();
    assert_eq!((placed[1].item.from, placed[1].moving(), placed[1].item.length), (59, 1, 30));
}

#[test]
fn hand_edits_stay_when_the_page_is_drawn_again() {
    let mut timeline = Timeline::of_page(&page(&[("Ice", 60), ("Glass", 90), ("End", 30)]));
    let mut history = History::default();
    let glass = id(&timeline, "Glass");
    change(&mut timeline, &mut history, Command::Trim { id: glass.clone(), from: 10, length: 50, start: None });
    change(
        &mut timeline,
        &mut history,
        Command::Move { id: glass, index: Some(0), start: None, track: None, row: None, new_row: false },
    );
    let clip = Media { clip: "beach".into(), name: "beach".into(), kind: Kind::Video, frames: 40, ..Media::default() };
    let media = timeline.add_media(clip);
    change(
        &mut timeline,
        &mut history,
        Command::Add { media, track: None, index: Some(1), start: 0, row: None, new_row: false },
    );

    // one scene got longer, one is new, one is gone
    timeline.follow_page(&page(&[("Ice", 80), ("Water", 20), ("Glass", 90)]), &mut history);
    assert_eq!(
        main_track(&timeline),
        [("Glass", 0, 10, 50), ("beach", 50, 0, 40), ("Ice", 90, 0, 80), ("Water", 170, 0, 20), ("End", 190, 0, 30)]
    );
    let state = |name: &str| timeline.media.iter().find(|media| media.name == name).unwrap();
    assert_eq!((state("Glass").first, state("End").copy, state("Ice").copy), (100, Copy::Failed, Copy::Ready));

    // going back far enough gives the new page as it is drawn
    for _ in 0..3 {
        assert!(history.undo(&mut timeline));
    }
    assert!(timeline.is_as_drawn(), "{:?}", main_track(&timeline));
    assert_eq!(main_track(&timeline), [("Ice", 0, 0, 80), ("Water", 80, 0, 20), ("Glass", 100, 0, 90)]);
}

#[test]
fn scenes_are_found_again_with_another_name_or_the_same() {
    let mut timeline = Timeline::of_page(&page(&[("Ice", 60), ("Ice", 90)]));
    let mut history = History::default();
    let first = timeline.items[0].id.clone();
    change(
        &mut timeline,
        &mut history,
        Command::Move { id: first, index: Some(1), start: None, track: None, row: None, new_row: false },
    );
    timeline.follow_page(&page(&[("Ice", 50), ("Melting", 90)]), &mut history);
    assert_eq!(main_track(&timeline), [("Melting", 0, 0, 90), ("Ice", 90, 0, 50)]);
    let revision = timeline.revision;
    timeline.follow_page(&page(&[("Ice", 50), ("Melting", 90)]), &mut history);
    assert_eq!(timeline.revision, revision, "the same page changes nothing");
}

fn level(part: PageSound, volume: Option<f64>, silent: Option<bool>) -> Command {
    Command::PageSound { part, volume, silent }
}

#[test]
fn voice_and_effects_have_their_own_level_in_all_scenes() {
    let mut timeline = Timeline::of_page(&page(&[("Ice", 60), ("Glass", 90)]));
    let mut history = History::default();
    let was = serde_json::to_string(&timeline).unwrap();
    assert!(!was.contains("sounds"), "a video nobody changed is stored as before");
    change(&mut timeline, &mut history, level(PageSound::Voice, Some(0.5), None));
    change(&mut timeline, &mut history, level(PageSound::Effects, None, Some(true)));
    let levels = timeline.page_levels();
    assert_eq!((levels.voice.loudness(), levels.effects.loudness(), levels.whole.loudness()), (0.5, 0.0, 1.0));
    assert!(!timeline.is_as_drawn());

    // halves, copies and scenes that are put there again are like the others
    let ice = id(&timeline, "Ice");
    change(&mut timeline, &mut history, Command::Split { id: ice, at: 30 });
    let glass = timeline.media.iter().find(|media| media.name == "Glass").unwrap().id.clone();
    let add = Command::Add { media: glass, track: None, index: Some(0), start: 0, row: None, new_row: false };
    change(&mut timeline, &mut history, add);
    let mut scenes = timeline.items.iter().filter(|item| item.track == Track::Main);
    assert!(scenes.clone().count() == 4 && scenes.all(|item| item.sounds == levels));
    assert!(
        timeline.items.iter().filter(|item| item.track != Track::Main).all(|item| item.sounds == PageLevels::default())
    );
    let kept: Timeline = serde_json::from_str(&serde_json::to_string(&timeline).unwrap()).unwrap();
    assert_eq!(kept, timeline);

    // one step each to go back
    for expected in [(0.5, 0.0), (0.5, 0.0), (0.5, 1.0), (1.0, 1.0)] {
        assert!(history.undo(&mut timeline));
        let levels = timeline.page_levels();
        assert_eq!((levels.voice.loudness(), levels.effects.loudness()), expected);
    }
    assert!(timeline.is_as_drawn());

    timeline.apply(&[level(PageSound::Voice, Some(9.0), None)], None).unwrap();
    assert_eq!(timeline.page_levels().voice.volume, 2.0);
    let mut empty = Timeline::default();
    assert_eq!(empty.apply(&[level(PageSound::Voice, None, Some(true))], None), Err(Refused::NoItem));
}

#[test]
fn music_that_gets_a_track_of_its_own_stays_in_a_cut_video() {
    let whole = Page { music: None, ..page(&[("Ice", 60), ("Glass", 90)]) };
    let mut timeline = Timeline::of_page(&whole);
    let mut history = History::default();
    let ice = id(&timeline, "Ice");
    change(&mut timeline, &mut history, level(PageSound::Whole, Some(0.6), None));
    change(&mut timeline, &mut history, Command::Trim { id: ice, from: 0, length: 40, start: None });
    let parts = page(&[("Ice", 60), ("Glass", 90)]);
    timeline.follow_page(&parts, &mut history);
    let music: Vec<_> = timeline.items.iter().filter(|item| item.track == Track::Music).cloned().collect();
    assert_eq!((music.len(), music[0].start, music[0].length, music[0].volume), (1, 0, 150, 0.6));
    let levels = timeline.page_levels();
    assert_eq!((levels.voice.volume, levels.effects.volume, levels.whole.volume), (0.6, 0.6, 1.0));
    let revision = timeline.revision;
    timeline.follow_page(&parts, &mut history);
    assert_eq!(timeline.revision, revision);

    // music the user took away does not come back
    change(&mut timeline, &mut history, Command::Delete { ids: vec![music[0].id.clone()] });
    timeline.follow_page(&page(&[("Ice", 70), ("Glass", 90)]), &mut history);
    assert!(timeline.items.iter().all(|item| item.track != Track::Music));
}
