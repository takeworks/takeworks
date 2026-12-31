//! Reads with the real models. They are too large for the project, so these tests run only on request:
//! `TAKEWORKS_VOICES=<folder with english and vietnamese> cargo test -p takeworks-voice -- --ignored`

use std::path::PathBuf;

use serde_json::{Value, json};
use takeworks_voice::{English, Reader, Sound, Vietnamese};

fn folder(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("TAKEWORKS_VOICES").expect("TAKEWORKS_VOICES names the folder with the voices"))
        .join(name)
}

#[test]
#[ignore = "needs the installed voices"]
fn english_words_tags_and_guesses_are_those_of_python() {
    let expected: Value = serde_json::from_str(include_str!("fixtures/english.json")).unwrap();
    let reader = Reader::open(&folder("english/english")).unwrap();
    let mut different = Vec::new();
    for line in expected["lines"].as_array().unwrap() {
        let words = reader.words(line["text"].as_str().unwrap());
        let words: Vec<Value> =
            words.iter().map(|word| json!([word.text, word.tag, if word.space { " " } else { "" }])).collect();
        if json!(words) != line["tokens"] {
            different.push(format!("expected {}\nfound    {}", line["tokens"], json!(words)));
        }
    }
    for (word, sounds) in expected["guesses"].as_object().unwrap() {
        let found = reader.guess(word);
        if found != *sounds {
            different.push(format!("{word}: expected {sounds}, found {found}"));
        }
    }
    assert!(different.is_empty(), "{} differ\n{}", different.len(), different.join("\n"));
}

#[test]
#[ignore = "needs the installed voices"]
fn english_sentences_have_the_sounds_of_python() {
    let expected: Value = serde_json::from_str(include_str!("fixtures/english.json")).unwrap();
    let voice = English::open(&folder("english/models"), &folder("english/english")).unwrap();
    let mut different = Vec::new();
    for line in expected["lines"].as_array().unwrap() {
        for (name, accent) in [("af_heart", "us"), ("bf_emma", "gb")] {
            let found = voice.sounds(line["text"].as_str().unwrap(), name);
            if found != line[accent] {
                different.push(format!("expected {}\nfound    {found}", line[accent]));
            }
        }
    }
    assert!(different.is_empty(), "{} differ\n{}", different.len(), different.join("\n"));
}

#[test]
#[ignore = "needs the installed voices"]
fn vietnamese_texts_have_the_signs_of_python() {
    let expected: Value = serde_json::from_str(include_str!("fixtures/vietnamese.json")).unwrap();
    let voice = Vietnamese::open(&folder("vietnamese/models"), &folder("vietnamese/vietnamese")).unwrap();
    for text in expected["texts"].as_array().unwrap() {
        let parts = voice.parts(text["text"].as_str().unwrap());
        assert_eq!(json!(parts.iter().map(|part| &part.text).collect::<Vec<_>>()), text["chunks"]);
        assert_eq!(json!(parts.iter().map(|part| &part.signs).collect::<Vec<_>>()), text["phonemes"]);
        assert_eq!(json!(parts.iter().map(|part| &part.ids).collect::<Vec<_>>()), text["ids"]);
    }
}

/// Without chance, both voices must sound like the Python ones. The levels are compared because no two builds of the
/// model runner round exactly alike.
fn compare(readings: &Value, mut read: impl FnMut(&str, &str) -> Sound) {
    for (number, reading) in readings.as_array().unwrap().iter().enumerate() {
        let (text, voice) = (reading["text"].as_str().unwrap(), reading["voice"].as_str().unwrap());
        let sound = read(text, voice);
        if let Some(folder) = std::env::var_os("TAKEWORKS_SOUNDS") {
            sound.save(&PathBuf::from(folder).join(format!("{}-{number}-rust.wav", sound.rate))).unwrap();
        }
        assert_eq!(sound.samples.len(), reading["samples"], "{text}");
        let levels = sound
            .samples
            .chunks_exact(sound.rate as usize / 10)
            .map(|part| (part.iter().map(|sample| f64::from(sample * sample)).sum::<f64>() / part.len() as f64).sqrt());
        for (level, expected) in levels.zip(reading["levels"].as_array().unwrap()) {
            assert!((level - expected.as_f64().unwrap()).abs() < 0.004, "{text}: {level} instead of {expected}");
        }
    }
}

#[test]
#[ignore = "needs the installed voices"]
fn both_voices_sound_as_recorded() {
    let expected: Value = serde_json::from_str(include_str!("fixtures/sounds.json")).unwrap();
    let mut english = English::open(&folder("english/models"), &folder("english/english")).unwrap();
    compare(&expected["english"], |text, voice| english.read(text, voice).unwrap());
    let mut vietnamese = Vietnamese::open(&folder("vietnamese/models"), &folder("vietnamese/vietnamese")).unwrap();
    vietnamese.choice.freedom = 0.0;
    compare(&expected["vietnamese"], |text, voice| vietnamese.read(text, voice).unwrap());
}
