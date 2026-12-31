//! Captions stay with what is said, whatever is cut.

use takeworks_timeline::{
    CaptionLook, Command, History, Item, Kind, Look, Media, Refused, TextLook, Timeline, Track, Word, captions_of,
};

/// A word every ten pictures, from this picture of the file on.
fn words(text: &str, first: u32) -> Vec<Word> {
    let word = |(i, word): (usize, &str)| {
        let start = first + i as u32 * 10;
        Word { text: word.into(), start, end: start + 9 }
    };
    text.split(' ').enumerate().map(word).collect()
}

fn caption(text: &str, first: u32, look: CaptionLook) -> Item {
    let words = words(text, first);
    let until = words.last().unwrap().end + 1;
    Item::of_words(&words, until, &look.text(""), look.pace())
}

fn media(clip: &str, frames: u32) -> Media {
    Media { clip: clip.into(), name: clip.into(), kind: Kind::Video, frames, sound: true, ..Media::default() }
}

/// Two clips after each other, ten seconds each. Something is said in the first one at pictures 60 and 120.
fn talk(look: CaptionLook) -> Timeline {
    let mut timeline = Timeline::default();
    let (a, b) = (timeline.add_media(media("a", 300)), timeline.add_media(media("b", 300)));
    let add = |media: &str| Command::Add {
        media: media.into(),
        track: None,
        index: None,
        start: 0,
        row: None,
        new_row: false,
    };
    timeline.apply(&[add(&a), add(&b)], None).unwrap();
    timeline.caption(&a, vec![caption("Ice floats on water", 60, look), caption("and that is odd", 120, look)]);
    timeline
}

/// What is seen and when.
fn seen(timeline: &Timeline) -> Vec<(String, u32, u32)> {
    timeline.captions().iter().map(|line| (line.text().to_owned(), line.start, line.end)).collect()
}

fn line(text: &str, start: u32, end: u32) -> (String, u32, u32) {
    (text.to_owned(), start, end)
}

fn trim(id: &str, from: u32, length: u32) -> Command {
    Command::Trim { id: id.into(), from, length, start: None }
}

fn set(id: &str, text: TextLook) -> Command {
    Command::Set { ids: vec![id.into()], look: Look { text, ..Look::default() } }
}

#[test]
fn captions_go_where_their_sentence_goes() {
    let mut timeline = talk(CaptionLook::Clean);
    let both = vec![line("Ice floats on water", 60, 100), line("and that is odd", 120, 160)];
    assert_eq!(seen(&timeline), both);

    // another order
    timeline
        .apply(
            &[Command::Move { id: "i3".into(), index: Some(1), start: None, track: None, row: None, new_row: false }],
            None,
        )
        .unwrap();
    assert_eq!(seen(&timeline), [line("Ice floats on water", 360, 400), line("and that is odd", 420, 460)]);

    // a cut through a sentence hides nothing by itself
    timeline.apply(&[Command::Split { id: "i3".into(), at: 380 }], None).unwrap();
    assert_eq!(seen(&timeline)[0], line("Ice floats on water", 360, 400));

    // twice in the video, twice with its captions
    let second = "i7".to_owned();
    timeline.apply(&[Command::Duplicate { ids: vec![second.clone()] }], None).unwrap();
    let text: Vec<String> = seen(&timeline).into_iter().map(|line| line.0).collect();
    assert_eq!(text, ["Ice floats on water", "and that is odd", "on water", "and that is odd"]);
    timeline.apply(&[Command::Delete { ids: vec![second, "i3".into()] }], None).unwrap();
    assert_eq!(seen(&timeline).len(), 2);
}

#[test]
fn words_that_are_cut_out_come_back_with_the_picture() {
    let mut timeline = talk(CaptionLook::Clean);
    timeline.apply(&[trim("i3", 80, 200)], None).unwrap();
    assert_eq!(seen(&timeline), [line("on water", 0, 20), line("and that is odd", 40, 80)]);
    timeline.apply(&[trim("i3", 0, 138)], None).unwrap();
    assert_eq!(seen(&timeline), [line("Ice floats on water", 60, 100), line("and that", 120, 138)]);
    timeline.apply(&[trim("i3", 0, 300)], None).unwrap();
    assert_eq!(seen(&timeline)[1], line("and that is odd", 120, 160));
}

#[test]
fn a_corrected_word_keeps_its_time() {
    let mut timeline = talk(CaptionLook::Single);
    let id = timeline.items[2].id.clone();
    let say = |words: &str| set(&id, TextLook { words: Some(words.into()), ..TextLook::default() });
    let times = |timeline: &Timeline| timeline.items[2].caption.as_ref().unwrap().words.clone();

    timeline.apply(&[say("Eis floats on water!")], None).unwrap();
    assert_eq!(times(&timeline), [0, 10, 20, 30]);
    timeline.apply(&[say("Eis water!")], None).unwrap();
    assert_eq!(times(&timeline), [0, 30]);
    // new ones share the time between their neighbours
    timeline.apply(&[say("Eis really does water!")], None).unwrap();
    let now = times(&timeline);
    assert!(now[0] == 0 && now[1] > 0 && now[1] < now[2] && now[2] < 30 && now[3] == 30, "{now:?}");
    assert_eq!(timeline.apply(&[say("  ")], None), Err(Refused::NoWords));
}

#[test]
fn captions_are_split_and_joined() {
    let mut timeline = talk(CaptionLook::Clean);
    let id = timeline.items[2].id.clone();
    timeline.apply(&[Command::SplitCaption { id: id.clone(), word: 1 }], None).unwrap();
    let three = vec![line("Ice", 60, 70), line("floats on water", 70, 100), line("and that is odd", 120, 160)];
    assert_eq!(seen(&timeline), three);
    // at the playhead: between two words
    timeline.apply(&[Command::Split { id: timeline.items[3].id.clone(), at: 85 }], None).unwrap();
    assert_eq!(seen(&timeline)[1..3], [line("floats on", 70, 90), line("water", 90, 100)]);

    let ids: Vec<String> = timeline.items[2..].iter().map(|item| item.id.clone()).collect();
    timeline.apply(&[Command::JoinCaptions { ids }], None).unwrap();
    assert_eq!(seen(&timeline), [line("Ice floats on water and that is odd", 60, 160)]);
    assert_eq!(timeline.items[2].caption.as_ref().unwrap().words, [0, 10, 20, 30, 60, 70, 80, 90]);
    let nowhere = Command::SplitCaption { id: timeline.items[2].id.clone(), word: 0 };
    assert_eq!(timeline.apply(&[nowhere], None), Err(Refused::TooShort));
}

#[test]
fn a_few_words_at_a_time() {
    let mut timeline = talk(CaptionLook::Pair);
    let shown = |timeline: &Timeline| -> Vec<(String, Option<usize>, u32, u32)> {
        let all = timeline.writings();
        all.iter().map(|w| (w.text.words.clone(), w.light.map(|light| light.0), w.start, w.end)).collect()
    };
    let step = |text: &str, light, start, end| (text.to_owned(), light, start, end);
    let first = [
        step("Ice floats", Some(0), 60, 70),
        step("Ice floats", Some(1), 70, 80),
        step("on water", Some(0), 80, 90),
        step("on water", Some(1), 90, 100),
    ];
    assert_eq!(shown(&timeline)[..4], first);

    // a cut does not pair the words in another way
    timeline.apply(&[trim("i3", 70, 200)], None).unwrap();
    assert_eq!(shown(&timeline)[..2], [step("floats", None, 0, 10), step("on water", Some(0), 10, 20)]);

    let ids: Vec<String> = timeline.items[2..].iter().map(|item| item.id.clone()).collect();
    let single = TextLook { caption: Some(CaptionLook::Single), ..TextLook::default() };
    timeline.apply(&[trim("i3", 0, 300), set(&ids[0], single.clone()), set(&ids[1], single)], None).unwrap();
    assert_eq!(shown(&timeline)[3], step("water", None, 90, 100));

    // every picture has the words that belong to it, and never two captions
    for at in 0..timeline.frames() {
        assert!(timeline.writings_at(at).len() <= 1);
    }
}

#[test]
fn a_caption_can_be_moved_added_and_taken_back() {
    let mut timeline = talk(CaptionLook::Film);
    let id = timeline.items[2].id.clone();
    let (mut history, before) = (History::default(), timeline.items.clone());
    timeline
        .apply(
            &[Command::Move { id: id.clone(), index: None, start: Some(50), track: None, row: None, new_row: false }],
            None,
        )
        .unwrap();
    history.keep(before.clone());
    assert_eq!(seen(&timeline)[0], line("Ice floats on water", 50, 90));
    // the next one is never covered
    timeline.apply(&[trim(&id, 50, 100)], None).unwrap();
    assert_eq!(seen(&timeline)[0], line("Ice floats on water", 50, 120));
    assert!(history.undo(&mut timeline));
    assert_eq!(timeline.items, before);

    let text = TextLook { words: Some("Look here".into()), ..TextLook::default() };
    timeline.apply(&[Command::AddCaption { start: 400, length: None, text: text.clone() }], None).unwrap();
    let new = timeline.items.last().unwrap();
    assert_eq!((new.track, new.media.as_str(), new.from), (Track::Captions, "m2", 100));
    assert_eq!(new.text.as_ref().unwrap().size, CaptionLook::Film.text("").size, "it looks like the others");
    assert_eq!(seen(&timeline)[2], line("Look here", 400, 460));
    let late = Command::AddCaption { start: 4000, length: None, text };
    assert_eq!(timeline.apply(&[late], None), Err(Refused::NoSpeech));

    let look = TextLook { caption: Some(CaptionLook::Box), ..TextLook::default() };
    assert_eq!(timeline.apply(&[set("i3", look)], None), Err(Refused::NoCaption));
}

#[test]
fn captions_are_saved_and_read() {
    let timeline = talk(CaptionLook::Spoken);
    let saved = serde_json::to_string(&timeline).unwrap();
    assert_eq!(serde_json::from_str::<Timeline>(&saved).unwrap(), timeline);
    let add = r##"{"do": "set", "ids": ["i5"], "caption": "pair", "at_once": 3, "light": null}"##;
    let Command::Set { look, .. } = serde_json::from_str(add).unwrap() else { panic!() };
    assert_eq!((look.text.caption, look.text.at_once, look.text.light), (Some(CaptionLook::Pair), Some(3), Some(None)));
}

#[test]
fn speech_becomes_lines_that_can_be_read() {
    let mut said =
        words("Most things sink. Yes. But when water freezes, it grows, and so the ice on a lake stays on top", 0);
    said.extend(words("until spring", 400));
    let lines = captions_of(&said, 30);
    let text: Vec<String> =
        lines.iter().map(|(words, _)| words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(text[0], "Most things sink.");
    assert_eq!(text.last().unwrap(), "until spring");
    assert!(text.iter().all(|line| line.chars().count() <= 36), "{text:?}");
    assert_eq!(text.join(" ").split(' ').count(), said.len(), "no word is lost");
    // no flicker between two that follow each other
    assert_eq!(lines[0].1, lines[1].0[0].start);
}

/// Words with the gap before each, as `Nên:21`. Each lasts 8 pictures.
fn heard(text: &str) -> Vec<Word> {
    let mut at = 0;
    let word = |word: &str| {
        let (text, gap) = word.split_once(':').unwrap_or((word, "0"));
        let start = at + gap.parse::<u32>().unwrap();
        at = start + 8;
        Word { text: text.into(), start, end: at }
    };
    text.split(' ').map(word).collect()
}

fn phrases(words: &[Word]) -> Vec<String> {
    let lines = captions_of(words, 34);
    lines.iter().map(|(words, _)| words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")).collect()
}

#[test]
fn a_new_sentence_begins_a_new_caption_without_a_full_stop() {
    // as the recognizer writes Vietnamese that is spoken fast
    let said = "Đạo diễn Charles Russo Còn cả:18 là đã gọi điện báo trước Còn:31 chuyện Scott:8 có trở lại Trong phim:20 này hay không còn trong phim khác thì chưa rõ của Scott";
    let said = heard(said);
    let lines = phrases(&said);
    let begins = |words: &str| lines.iter().any(|line| line.starts_with(words));
    assert!(begins("Còn cả là") && begins("Còn chuyện Scott có") && begins("Trong phim này"), "{lines:?}");
    // a name is no new sentence
    assert!(!begins("Scott") && !begins("Charles") && !begins("Russo"), "{lines:?}");
    assert_eq!(lines.join(" ").split(' ').count(), said.len(), "no word is lost");

    // no word is left alone, whether somebody hesitated before it or after it
    let lines = phrases(&heard("Tức Endman đã hy sinh:23 Đạo:6 diễn Russo Thì:9 Mabel:14 chưa công bố"));
    assert_eq!(lines, ["Tức Endman đã hy sinh", "Đạo diễn Russo", "Thì Mabel chưa công bố"]);

    // where there are full stops they decide
    let marked = heard("We met in the Park. And the park was in the US with us. The Hague is far.");
    assert_eq!(phrases(&marked)[0], "We met in the Park.");
    assert!(phrases(&marked).iter().all(|line| !line.starts_with("US")));
}
