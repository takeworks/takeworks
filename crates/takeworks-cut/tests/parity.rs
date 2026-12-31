//! Compares the cuts with what the Python code before them decided. `fixtures/cuts.json` holds its numbers for invented
//! speech: a tone where somebody speaks, silence elsewhere.

use serde_json::Value;
use takeworks_cut::{Footage, Kept, Loudness, Part, RATE, Word, check_plan, cut, cut_recording, fit_words, settle};

fn cases() -> Value {
    serde_json::from_str(include_str!("fixtures/cuts.json")).unwrap()
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

/// The sound the fixtures were made with.
fn tone(case: &Value, channels: usize) -> Vec<i16> {
    let voiced: Vec<[f64; 2]> = read(&case["voiced"]);
    let spans: Vec<[usize; 2]> = voiced.iter().map(|span| span.map(|s| (s * RATE as f64).round() as usize)).collect();
    let sample = |i: usize| {
        let speaks = spans.iter().any(|[from, to]| (*from..*to).contains(&i));
        let wave = (std::f64::consts::TAU * 200.0 * i as f64 / RATE as f64).sin() * 0.4;
        if speaks { (wave * 32767.0) as i16 } else { 0 }
    };
    let count = case["seconds"].as_u64().unwrap() as usize * RATE;
    (0..count).flat_map(|i| std::iter::repeat_n(sample(i), channels)).collect()
}

fn assert_sentences(ours: &[takeworks_video::Sentence], theirs: &Value) {
    let theirs: Vec<takeworks_video::Sentence> = read(theirs);
    assert_eq!(ours.len(), theirs.len());
    for (ours, theirs) in ours.iter().zip(&theirs) {
        assert_eq!(ours, theirs);
    }
}

#[test]
fn plans_are_checked_the_same_way() {
    let plans = &cases()["plans"];
    let words: Vec<Word> = read(&plans["words"]);
    for case in plans["cases"].as_array().unwrap() {
        let plan = check_plan(&case["answer"], &words);
        let expected = &case["plan"];
        assert_eq!(plan.mistakes.len() as u64, case["errors"], "{:?}", plan.mistakes);
        let ours = serde_json::to_value(&plan.narration).unwrap();
        for field in ["stuck", "key_words", "show_captions", "name"] {
            assert_eq!(ours[field], expected[field], "{field}");
        }
        assert_eq!(ours["caption_size"].as_f64(), expected["caption_size"].as_f64());
        assert_eq!(ours["scenes"], expected["scenes"]);
    }
}

#[test]
fn a_cut_is_the_same_to_the_picture() {
    let case = &cases()["cut"];
    let (words, parts): (Vec<Word>, Vec<Part>) = (read(&case["words"]), read(&case["region"]));
    let scenes = case["narration"]["scenes"].as_array().unwrap();
    let kept: Vec<Kept> = scenes.iter().flat_map(|scene| read::<Vec<Kept>>(&scene["sentence"])).collect();
    let board: Vec<usize> =
        case["narration"]["stuck"].as_array().unwrap().iter().map(|line| read(&line["o"])).collect();
    let sounds = [tone(case, 2)];
    let mut cut = cut(Footage { parts: &parts, sounds: &sounds, words: &words }, &kept, &board).unwrap();
    assert_eq!(serde_json::to_value(&cut.pieces).unwrap(), case["pieces"]);
    assert_eq!(cut.duration, case["duration"].as_f64().unwrap());
    // the duration is rounded to a thousandth of a second
    let seconds = cut.samples.len() as f64 / 2.0 / RATE as f64;
    assert!((seconds - cut.duration).abs() < 0.001, "{seconds} seconds of sound");
    fit_words(&mut cut.sentences, &Loudness::of(&cut.samples, 2), cut.duration);
    assert_sentences(&cut.sentences, &case["sentences"]);
    assert_eq!(cut.board, read::<Vec<f64>>(&case["end_mark"]));

    let pauses = Loudness::of(&sounds[0], 2).pauses(100).into_iter();
    let pauses: Vec<[f64; 2]> = pauses.map(|(a, b)| [100.0 + a as f64 / 100.0, 100.0 + b as f64 / 100.0]).collect();
    assert_eq!(pauses, read::<Vec<[f64; 2]>>(&case["pauses"]));
}

#[test]
fn a_word_pinned_to_a_breath_moves() {
    let case = &cases()["settle"];
    let mut sound = vec![0.0; 1000];
    for [from, to, loud] in read::<Vec<[f64; 3]>>(&case["loud"]) {
        sound[from as usize..to as usize].fill(loud);
    }
    let mut words: Vec<Word> = read(&case["before"]);
    settle(&mut words, &[Part { start: 0.0, end: 10.0, offset: 0.0 }], &[Loudness(sound)]);
    assert_eq!(words, read::<Vec<Word>>(&case["after"]));
}

#[test]
fn a_recording_loses_its_stumbles() {
    let case = &cases()["recording"];
    let words: Vec<Word> = read(&case["words"]);
    let (passages, script): (Vec<[usize; 2]>, Vec<String>) = (read(&case["passage"]), read(&case["script"]));
    let passages: Vec<_> = passages.iter().zip(script).map(|([a, b], text)| (*a, *b, text)).collect();
    let voice = cut_recording(&tone(case, 1), &words, &passages, 0.9).unwrap();
    assert_eq!(voice.samples.len() as u64, case["samples"]);
    assert_eq!(voice.duration, case["duration"].as_f64().unwrap());
    assert_sentences(&voice.sentences, &case["sentences"]);
}

#[test]
fn what_cannot_be_cut_is_refused() {
    let words = [Word("Tea".into(), 0.1, 0.4, 0)];
    let footage =
        Footage { parts: &[Part { start: 0.0, end: 1.0, offset: 0.0 }], sounds: &[vec![0; 96_000]], words: &words };
    let keep = |until, skip| [Kept { started: 0, until, wording: "Tea".into(), skip }];
    assert!(cut(footage, &keep(3, Vec::new()), &[]).is_none(), "a word that is not there");
    assert!(cut(footage, &keep(0, vec![[-1.0, 2.0]]), &[]).is_none(), "everything is skipped");
    assert!(cut(footage, &keep(0, Vec::new()), &[7]).is_some());
    assert!(cut_recording(&[], &words, &[(0, 0, "Tea".into())], 1.0).is_none());
}
