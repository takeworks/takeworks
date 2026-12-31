//! Editing a video by its words: cuts, silences, fillers, speed, duplicates, layers, music, undo and drawn scenes.

use std::collections::HashMap;

use takeworks_timeline::{
    CaptionLook, Command, CutSpan, History, Item, Kind, LONG_SILENCE, Look, Media, Page, PageScene, Refused, RowLook,
    SILENCE_PAD, Speed, TextLook, Timeline, Track, Word, WordFix, apply_word_fixes, cut_fillers, cut_silences,
    cut_words, restore_cut, transcript_of,
};

fn video(clip: &str, frames: u32) -> Media {
    Media { clip: clip.into(), name: clip.into(), kind: Kind::Video, frames, sound: true, ..Media::default() }
}

fn audio(clip: &str, frames: u32) -> Media {
    Media { clip: clip.into(), name: clip.into(), kind: Kind::Audio, frames, sound: true, ..Media::default() }
}

fn add(media: &str, track: Option<Track>, start: u32) -> Command {
    Command::Add { media: media.into(), track, index: None, start, row: None, new_row: false }
}

fn word(text: &str, start: u32, end: u32) -> Word {
    Word { text: text.into(), start, end }
}

fn words_map(id: &str, list: Vec<Word>) -> HashMap<String, Vec<Word>> {
    HashMap::from([(id.to_owned(), list)])
}

#[test]
fn deleting_a_sentence_cuts_video_and_can_be_restored_or_undone() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 300));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();
    let heard = vec![
        word("First", 10, 25),
        word("sentence.", 27, 45),
        word("Delete", 60, 75),
        word("this", 77, 90),
        word("part.", 92, 110),
        word("Keep", 130, 145),
        word("the", 147, 155),
        word("rest.", 157, 180),
    ];
    let map = words_map(&m1, heard.clone());
    timeline.caption(&m1, vec![Item::of_words(&heard, 200, &CaptionLook::Clean.text(""), CaptionLook::Clean.pace())]);

    let before = timeline.items.clone();
    let mut history = History::default();
    history.keep(before.clone());

    // Cut "Delete this part." (frames 60..110 = 50 frames).
    let commands = cut_words(&timeline, &[CutSpan::new(60, 110)]).unwrap();
    assert_eq!(
        commands,
        vec![
            Command::Split { id: "i2".into(), at: 110 },
            Command::Trim { id: "i2".into(), from: 0, length: 60, start: None },
        ]
    );
    timeline.apply(&commands, None).unwrap();

    // Total length shrank by 50 frames, and the cut creates a non-contiguous boundary (so 4 ms soft fade applies).
    assert_eq!(timeline.frames(), 250);
    let main: Vec<_> = timeline.placed().into_iter().filter(|p| p.item.track == Track::Main).collect();
    assert_eq!(main.len(), 2);
    assert_eq!((main[0].start, main[0].item.from, main[0].item.length), (0, 0, 60));
    assert_eq!((main[1].start, main[1].item.from, main[1].item.length), (60, 110, 190));
    assert_ne!(main[0].item.from + main[0].item.length, main[1].item.from);

    // Transcript reflects remaining words shifted up, and lists the cut words as restorable.
    let transcript = transcript_of(&timeline, &map);
    let kept: Vec<&str> = transcript.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(kept, ["First", "sentence.", "Keep", "the", "rest."]);
    assert_eq!(transcript.words[2].start, 80); // 130 - 50
    assert_eq!(transcript.cut_out.len(), 1);
    assert_eq!(transcript.cut_out[0].words, ["Delete", "this", "part."]);
    assert_eq!(transcript.cut_out[0].at, 60);

    // Captions automatically hide the cut words.
    let captions: Vec<String> = timeline.captions().iter().map(|line| line.text().to_owned()).collect();
    assert_eq!(captions, ["First sentence.", "Keep the rest."]);

    // Bringing cut words back via restore_cut restores length and joins seamlessly.
    let restore = restore_cut(&timeline, &transcript.cut_out[0].before, transcript.cut_out[0].to).unwrap();
    timeline.apply(&restore, None).unwrap();
    assert_eq!(timeline.frames(), 300);
    let restored = transcript_of(&timeline, &map);
    assert_eq!(restored.words.len(), 8);
    assert!(restored.cut_out.is_empty());

    // Undo also brings the timeline back to its exact original items.
    assert!(history.undo(&mut timeline));
    assert_eq!(timeline.items, before);
}

#[test]
fn short_two_frame_words_and_edges_cut_cleanly() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 120));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();

    // 2-frame filler inside clip (smaller than SHORTEST = 3): works via Split + Trim.
    let commands = cut_words(&timeline, &[CutSpan::new(44, 46)]).unwrap();
    timeline.apply(&commands, None).unwrap();
    assert_eq!(timeline.frames(), 118);

    // Cut near left edge (absorbs 2-frame sliver) and near right edge.
    let commands = cut_words(&timeline, &[CutSpan::new(2, 12), CutSpan::new(108, 117)]).unwrap();
    timeline.apply(&commands, None).unwrap();
    assert_eq!(timeline.frames(), 96);

    // Cutting the entire last main item is refused so the video is never left empty.
    assert_eq!(cut_words(&timeline, &[CutSpan::new(0, 96)]), Err(Refused::LastPicture));
}

#[test]
fn speed_clips_keep_speed_and_cut_exact_words() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("fast", 300));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();
    timeline.apply(&[Command::Speed { ids: vec!["i2".into()], speed: Speed::of(2.0) }], None).unwrap();
    assert_eq!(timeline.frames(), 150);

    // File frames: "hello" 60..80, silence 80..140 (60 file frames = 30 played frames = 1.0s at 2x), "world" 140..160.
    let map = words_map(&m1, vec![word("hello", 60, 80), word("world", 140, 160)]);
    let transcript = transcript_of(&timeline, &map);
    assert_eq!((transcript.words[0].start, transcript.words[0].end), (30, 40));
    assert_eq!((transcript.words[1].start, transcript.words[1].end), (70, 80));

    // Leading silence (30 > 21), interior silence (30 > 21), trailing silence (70 > 21).
    assert_eq!(transcript.silences.len(), 3);
    let interior = transcript.silences[1];
    assert_eq!((interior.start, interior.end), (40, 70));
    assert_eq!((interior.cut_start, interior.cut_end), (40 + SILENCE_PAD, 70 - SILENCE_PAD));

    // Cutting just the interior silence keeps 2x speed on both halves and leaves 2 * SILENCE_PAD between words.
    let commands = cut_words(&timeline, &[interior.cut()]).unwrap();
    timeline.apply(&commands, None).unwrap();
    let main: Vec<_> = timeline.placed().into_iter().filter(|p| p.item.track == Track::Main).collect();
    assert_eq!(main.len(), 2);
    assert_eq!(main[0].item.speed, Speed::of(2.0));
    assert_eq!(main[1].item.speed, Speed::of(2.0));
    let after = transcript_of(&timeline, &map);
    assert_eq!(after.words[1].start - after.words[0].end, 2 * SILENCE_PAD);

    // Slow motion (0.5x): a 14-frame file gap becomes 28 played frames (> 21) so it IS detected as a long silence.
    let mut slow = Timeline::default();
    let m2 = slow.add_media(video("slow", 100));
    slow.apply(&[add(&m2, None, 0)], None).unwrap();
    slow.apply(&[Command::Speed { ids: vec!["i2".into()], speed: Speed::of(0.5) }], None).unwrap();
    let slow_map = words_map(&m2, vec![word("one", 10, 20), word("two", 34, 44)]);
    let slow_t = transcript_of(&slow, &slow_map);
    assert_eq!(slow_t.words[0].end, 40);
    assert_eq!(slow_t.words[1].start, 68);
    assert!(slow_t.silences.iter().any(|s| s.start == 40 && s.end == 68));
}

#[test]
fn duplicate_clip_only_cuts_the_selected_occurrence() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("clip", 100));
    timeline.apply(&[add(&m1, None, 0), Command::Duplicate { ids: vec!["i2".into()] }], None).unwrap();
    assert_eq!(timeline.frames(), 200);

    let map = words_map(&m1, vec![word("Hello", 10, 25), word("world", 30, 50), word("again", 60, 80)]);
    let transcript = transcript_of(&timeline, &map);
    assert_eq!(transcript.words.len(), 6);
    // Identical duplicate is NOT mistaken for a cut-out gap.
    assert!(transcript.cut_out.is_empty());

    // Cut "world" in the SECOND copy (frames 130..150).
    let second_world = &transcript.words[4];
    assert_eq!((second_world.text.as_str(), second_world.start, second_world.end), ("world", 130, 150));
    timeline
        .apply(&[Command::CutWords { ranges: vec![CutSpan::new(second_world.start, second_world.end)] }], None)
        .unwrap();

    assert_eq!(timeline.frames(), 180);
    let after = transcript_of(&timeline, &map);
    let texts: Vec<&str> = after.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(texts, ["Hello", "world", "again", "Hello", "again"]);
    assert_eq!(after.cut_out.len(), 1);
    assert_eq!(after.cut_out[0].words, ["world"]);
}

#[test]
fn music_stays_put_and_layers_and_effects_follow() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 300));
    let song = timeline.add_media(audio("song", 400));
    let sfx = timeline.add_media(audio("pop", 30));
    let text = TextLook { words: Some("Note".into()), ..TextLook::default() };
    timeline
        .apply(
            &[
                add(&m1, None, 0),
                add(&song, Some(Track::Music), 10),
                add(&sfx, Some(Track::Effects), 200),
                Command::AddText { start: 200, length: Some(60), row: None, new_row: false, text },
            ],
            None,
        )
        .unwrap();

    // Cut frames 60..110 (50 frames) before the layer and sound effect at 200.
    timeline.apply(&[Command::CutWords { ranges: vec![CutSpan::new(60, 110)] }], None).unwrap();

    let placed = timeline.placed();
    let music = placed.iter().find(|p| p.item.track == Track::Music).unwrap();
    let effect = placed.iter().find(|p| p.item.track == Track::Effects).unwrap();
    let layer = placed.iter().find(|p| p.item.track == Track::Layer).unwrap();
    assert_eq!(music.start, 10, "music stays where it is");
    assert_eq!(effect.start, 150, "effect moves up with the picture");
    assert_eq!(layer.start, 150, "layer moves up with the picture");

    // Restoring shifts layer and effect back to 200 while music stays at 10.
    let first_id = timeline.items.iter().find(|i| i.track == Track::Main).unwrap().id.clone();
    let restore = restore_cut(&timeline, &first_id, 110).unwrap();
    timeline.apply(&restore, None).unwrap();
    let placed = timeline.placed();
    assert_eq!(placed.iter().find(|p| p.item.track == Track::Music).unwrap().start, 10);
    assert_eq!(placed.iter().find(|p| p.item.track == Track::Effects).unwrap().start, 200);
    assert_eq!(placed.iter().find(|p| p.item.track == Track::Layer).unwrap().start, 200);
}

#[test]
fn long_silences_helper_respects_threshold_and_padding() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 200));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();

    // Gap 1: exactly LONG_SILENCE (21 frames = 0.70 s) -> NOT cut.
    // Gap 2: LONG_SILENCE + 1 (22 frames = 0.73 s) -> cut, leaving SILENCE_PAD on both sides.
    let map = words_map(
        &m1,
        vec![
            word("One", 5, 20),
            word("two", 20 + LONG_SILENCE, 55),
            word("three", 55 + LONG_SILENCE + 1, 90),
            word("end", 92, 190),
        ],
    );
    let transcript = transcript_of(&timeline, &map);
    assert_eq!(transcript.silences.len(), 1);
    let silence = transcript.silences[0];
    assert_eq!((silence.start, silence.end), (55, 55 + LONG_SILENCE + 1));
    assert_eq!((silence.cut_start, silence.cut_end), (55 + SILENCE_PAD, 55 + LONG_SILENCE + 1 - SILENCE_PAD));

    let commands = cut_silences(&timeline, &transcript).unwrap();
    timeline.apply(&commands, None).unwrap();
    // Second run finds zero long silences left.
    let after = transcript_of(&timeline, &map);
    assert!(after.silences.is_empty(), "{:?}", after.silences);
}

#[test]
fn filler_helper_only_marks_standalone_fillers() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 400));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();

    let heard = vec![
        word("Ờ,", 10, 14),         // filler: start + comma
        word("con", 15, 20),        // keep
        word("mèo", 21, 26),        // keep
        word("thấy,", 27, 34),      // keep
        word("à,", 35, 38),         // filler: comma before + comma after
        word("gọi", 39, 44),        // keep
        word("đi", 45, 50),         // keep
        word("đâu", 51, 56),        // keep
        word("à?", 57, 62),         // NOT filler: attached to "đâu" with no pause/punct before
        word("Ở", 75, 80),          // NOT filler: different tone ("ở")
        word("nhà", 81, 86),        // keep
        word("Um,", 95, 102),       // filler: English standalone
        word("umbrella", 103, 115), // NOT filler: substring
        word("uh-oh", 125, 134),    // NOT filler: compound
        word("uh", 145, 152),       // filler: pure hesitation
        word("ừm,", 160, 168),      // filler: Vietnamese pure hesitation
        word("20", 175, 180),       // keep
        word("mm", 181, 186),       // NOT filler: measurement between words
        word("wide.", 187, 196),    // keep
    ];
    let map = words_map(&m1, heard);
    let transcript = transcript_of(&timeline, &map);
    let fillers: Vec<&str> = transcript.words.iter().filter(|w| w.filler).map(|w| w.text.as_str()).collect();
    assert_eq!(fillers, ["Ờ,", "à,", "Um,", "uh", "ừm,"]);

    let commands = cut_fillers(&timeline, &transcript).unwrap();
    timeline.apply(&commands, None).unwrap();
    let after = transcript_of(&timeline, &map);
    assert!(after.words.iter().all(|w| !w.filler), "{:?}", after.words);
    assert!(after.words.iter().any(|w| w.text == "à?"));
    assert!(after.words.iter().any(|w| w.text == "umbrella"));
    assert!(after.words.iter().any(|w| w.text == "mm"));
}

#[test]
fn drawn_scenes_and_locked_rows_are_refused() {
    let mut drawn = Timeline::of_page(&Page {
        scenes: vec![PageScene { name: "Intro".into(), first: 0, frames: 90 }],
        music: None,
    });
    assert_eq!(cut_words(&drawn, &[CutSpan::new(10, 30)]), Err(Refused::DrawnScene));
    assert_eq!(
        drawn.apply(&[Command::CutWords { ranges: vec![CutSpan::new(10, 30)] }], None),
        Err(Refused::DrawnScene)
    );
    assert!(transcript_of(&drawn, &words_map(&drawn.media[0].id, vec![word("Hi", 10, 20)])).words.is_empty());

    let mut locked = Timeline::default();
    let m1 = locked.add_media(video("talk", 120));
    locked
        .apply(
            &[
                add(&m1, None, 0),
                Command::Row { track: Track::Main, row: 0, look: RowLook { locked: Some(true), ..RowLook::default() } },
            ],
            None,
        )
        .unwrap();
    assert_eq!(cut_words(&locked, &[CutSpan::new(10, 30)]), Err(Refused::Locked));
}

#[test]
fn cut_words_command_round_trips_json() {
    let raw = r#"{"do":"cut_words","ranges":[{"start":30,"end":60},{"start":120,"end":150}]}"#;
    let command: Command = serde_json::from_str(raw).unwrap();
    assert_eq!(command, Command::CutWords { ranges: vec![CutSpan::new(30, 60), CutSpan::new(120, 150)] });
}

#[test]
fn fixing_a_word_keeps_its_time_updates_untouched_captions_and_undoes_in_one_step() {
    let mut timeline = Timeline::default();
    let m1 = timeline.add_media(video("talk", 300));
    timeline.apply(&[add(&m1, None, 0)], None).unwrap();
    let heard = vec![
        word("Endman", 10, 25),
        word("met", 27, 40),
        word("Endman.", 45, 65),
        word("Good", 80, 95),
        word("day", 97, 110),
    ];
    let map = words_map(&m1, heard.clone());
    // Two caption items made from the heard words.
    let cap1 = Item::of_words(&heard[..3], 70, &CaptionLook::Clean.text(""), CaptionLook::Clean.pace());
    let cap2 = Item::of_words(&heard[3..], 120, &CaptionLook::Clean.text(""), CaptionLook::Clean.pace());
    timeline.caption(&m1, vec![cap1, cap2]);
    let cap1_id = timeline.items.iter().find(|i| i.track == Track::Captions).unwrap().id.clone();
    let orig_times = timeline.items.iter().find(|i| i.id == cap1_id).unwrap().caption.as_ref().unwrap().words.clone();

    // Hand-edit the SECOND "Endman." in cap1 to "Hero." BEFORE fixing words in the Words panel.
    let hand_edit = Command::Set {
        ids: vec![cap1_id.clone()],
        look: Look {
            text: TextLook { words: Some("Endman met Hero.".into()), ..TextLook::default() },
            ..Look::default()
        },
    };
    timeline.apply(&[hand_edit], None).unwrap();

    let mut history = History::default();
    let (before_items, before_fixes) = (timeline.items.clone(), timeline.fixes.clone());

    // Fix BOTH occurrences in one FixWords step: first was untouched, second was hand-edited in the caption.
    let fix = Command::FixWords {
        fixes: vec![
            WordFix { media: m1.clone(), at: 10, was: "Endman".into(), text: "Ant-Man".into() },
            WordFix { media: m1.clone(), at: 45, was: "Endman.".into(), text: "Ant-Man.".into() },
        ],
    };
    timeline.apply(&[fix], None).unwrap();
    history.keep_all(before_items.clone(), before_fixes.clone());

    // Words panel shows both corrected, keeping their exact times.
    let transcript = transcript_of(&timeline, &map);
    assert_eq!(transcript.words[0].text, "Ant-Man");
    assert_eq!((transcript.words[0].start, transcript.words[0].end, transcript.words[0].file_at), (10, 25, 10));
    assert_eq!(transcript.words[2].text, "Ant-Man.");
    assert_eq!((transcript.words[2].start, transcript.words[2].end, transcript.words[2].file_at), (45, 65, 45));

    // Existing caption updated the untouched word ("Endman" -> "Ant-Man") and KEPT the hand-edited word ("Hero.")!
    let cap1_now = timeline.items.iter().find(|i| i.id == cap1_id).unwrap();
    assert_eq!(cap1_now.text.as_ref().unwrap().words, "Ant-Man met Hero.");
    assert_eq!(cap1_now.caption.as_ref().unwrap().words, orig_times, "caption word times stay exact");

    // Captions made later from heard words pick up all fixes via apply_word_fixes.
    let fixed_for_captions = apply_word_fixes(&timeline, &m1, heard.clone());
    assert_eq!(fixed_for_captions[0].text, "Ant-Man");
    assert_eq!(fixed_for_captions[2].text, "Ant-Man.");
    assert_eq!((fixed_for_captions[0].start, fixed_for_captions[0].end), (10, 25));

    // Undo reverts BOTH the caption and the Words panel in ONE step!
    assert!(history.undo(&mut timeline));
    assert_eq!(timeline.items, before_items);
    assert_eq!(timeline.fixes, before_fixes);
    assert_eq!(transcript_of(&timeline, &map).words[0].text, "Endman");
    assert_eq!(
        timeline.items.iter().find(|i| i.id == cap1_id).unwrap().text.as_ref().unwrap().words,
        "Endman met Hero."
    );

    // Redo restores both in ONE step!
    assert!(history.redo(&mut timeline));
    assert_eq!(transcript_of(&timeline, &map).words[0].text, "Ant-Man");
    assert_eq!(
        timeline.items.iter().find(|i| i.id == cap1_id).unwrap().text.as_ref().unwrap().words,
        "Ant-Man met Hero."
    );

    // Empty fix and drawn-scene fix are refused.
    let empty =
        Command::FixWords { fixes: vec![WordFix { media: m1, at: 10, was: "Ant-Man".into(), text: "  ".into() }] };
    assert_eq!(timeline.apply(&[empty], None), Err(Refused::NoWords));
    let mut drawn = Timeline::of_page(&Page {
        scenes: vec![PageScene { name: "Intro".into(), first: 0, frames: 90 }],
        music: None,
    });
    let on_scene = Command::FixWords {
        fixes: vec![WordFix { media: drawn.media[0].id.clone(), at: 10, was: "Hi".into(), text: "Hey".into() }],
    };
    assert_eq!(drawn.apply(&[on_scene], None), Err(Refused::DrawnScene));
}
