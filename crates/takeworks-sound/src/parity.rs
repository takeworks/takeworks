//! Compares with recorded answers: what the first version of TakeWorks, written in Python, made of the same input.

use std::{fs, path::Path, sync::LazyLock};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    Catalogue, Mix, PageSounds, RATE, Stop,
    beat::{Beats, beat_music},
    build_voice,
    drone::drone,
    measure, mix,
    random::Random,
    reverb::reverb,
    score::{Score, compose},
    signal::Stereo,
    wav::{Wav, replace, write_mono, write_stereo},
};

#[derive(Deserialize)]
struct Cases {
    every: usize,
    music: Vec<MusicCase>,
    room: Vec<[f64; 2]>,
    composed: Vec<ComposedCase>,
    song: Value,
    voices: Vec<VoiceCase>,
    effects: Vec<EffectsCase>,
    guide: String,
}

#[derive(Deserialize)]
struct MusicCase {
    duration: f64,
    peak_at: f64,
    ended: f64,
    on_grid: bool,
    beats: Value,
    drone: Vec<[f64; 2]>,
    beat_music: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct ComposedCase {
    duration: f64,
    #[serde(flatten)]
    score: Score,
    music: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct VoiceCase {
    video: Value,
    rate: u32,
    silent: bool,
    takes: Value,
    duration: f64,
    pace: Option<f64>,
    sentences: Value,
    samples: usize,
    sound: Vec<i16>,
}

#[derive(Deserialize)]
struct EffectsCase {
    page: String,
    sounds: Value,
    problems: Vec<String>,
}

static CASES: LazyLock<Cases> =
    LazyLock::new(|| serde_json::from_str(include_str!("../tests/fixtures/cases.json")).unwrap());

fn sounds() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/kits/sounds"))
}

/// Every kept sample is the same, up to rounding far below one step of a 16 bit file.
fn assert_same(sound: &Stereo, expected: &[[f64; 2]]) {
    assert_same_every(CASES.every, sound, expected);
}

fn assert_same_every(every: usize, sound: &Stereo, expected: &[[f64; 2]]) {
    let kept: Vec<_> = sound.iter().step_by(every).collect();
    assert_eq!(kept.len(), expected.len());
    for (i, (a, b)) in kept.into_iter().zip(expected).enumerate() {
        assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-6), "sample {i}: {a:?} and {b:?}");
    }
}

#[test]
fn music_sounds_the_same() {
    std::thread::scope(|threads| {
        for case in &CASES.music {
            threads.spawn(|| {
                let (mut random, stop) = (Random::new(5), Stop::default());
                assert_same(&drone(case.duration, &mut random, &stop).unwrap(), &case.drone);
                let beats = Beats::plan((case.peak_at, case.ended), case.duration, case.on_grid, 0.6);
                assert_eq!(serde_json::to_value(beats).unwrap(), case.beats);
                let music = beat_music(case.duration, &beats, &mut random, &stop).unwrap();
                assert_same(&music, &case.beat_music);
            });
        }
    });
}

#[test]
fn composed_music_is_the_same_in_every_mood() {
    std::thread::scope(|threads| {
        for case in &CASES.composed {
            threads.spawn(|| {
                let music = compose(case.duration, &case.score, &Stop::default()).unwrap();
                assert_same_every(CASES.every * 5, &music, &case.music);
            });
        }
    });
}

#[test]
fn the_big_room_sounds_the_same() {
    let tone = |t: f64| if t < 1.5 { (std::f64::consts::TAU * 220.0 * t).sin() * 0.4 } else { 0.0 };
    let voice: Vec<f64> = (0..3 * RATE as usize).map(|i| tone(i as f64 / RATE)).collect();
    assert_same(&reverb(&voice), &CASES.room);
}

/// A tone with drums on every half second, which stop for a while and come back louder.
fn song() -> Vec<f64> {
    let count = 60 * RATE as usize;
    let wave = |frequency: f64, i: usize| (std::f64::consts::TAU * frequency * i as f64 / RATE).sin();
    let mut song: Vec<f64> = (0..count).map(|i| 0.05 * wave(440.0, i)).collect();
    for beat in (0..120).filter(|beat| !(40..48).contains(beat)) {
        let gain = if beat < 48 { 0.25 } else { 0.8 };
        let start = ((0.37 + f64::from(beat) * 0.5) * RATE) as usize;
        for (i, sample) in song.iter_mut().skip(start).take((0.2 * RATE) as usize).enumerate() {
            *sample += gain * wave(55.0, i) * (-(i as f64) / RATE * 14.0).exp();
        }
    }
    song
}

#[test]
fn a_song_has_the_same_beat() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("song.wav");
    write_mono(&file, &song()).unwrap();
    assert_eq!(serde_json::to_value(measure(&file, &Stop::default()).unwrap()).unwrap(), CASES.song);

    let short = folder.path().join("short.wav");
    write_mono(&short, &vec![0.1; 48_000]).unwrap();
    assert!(measure(&short, &Stop::default()).unwrap_err().is_for_user());
    let quiet = folder.path().join("quiet.wav");
    write_mono(&quiet, &vec![0.0; 48_000 * 25]).unwrap();
    assert!(measure(&quiet, &Stop::default()).unwrap_err().is_for_user());
}

/// Reads a sentence aloud, one tone for every word.
fn speech(text: &str, k: usize, rate: u32) -> Vec<u8> {
    let count = ((0.4 + text.chars().count() as f64 * 0.055 + 0.5) * f64::from(rate)) as usize;
    let mut sound = vec![0.0; count];
    let mut at = 0.4;
    for (i, word) in text.split_whitespace().enumerate() {
        let length = 0.05 * word.chars().count() as f64 + 0.03;
        let frequency = (150 + 20 * (i % 4) + k * 7) as f64;
        for (i, sample) in sound.iter_mut().enumerate() {
            let t = i as f64 / f64::from(rate);
            if t >= at && t < at + length {
                *sample += (std::f64::consts::TAU * frequency * t).sin() * 0.3;
            }
        }
        at += length + 0.02;
    }
    let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    file.extend(rate.to_le_bytes());
    file.extend((rate * 2).to_le_bytes());
    file.extend(b"\x02\0\x10\0data");
    file.extend((count as u32 * 2).to_le_bytes());
    file.extend(sound.iter().flat_map(|sample| ((sample * 32767.0) as i16).to_le_bytes()));
    file
}

fn video(case: &VoiceCase) -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path();
    fs::create_dir_all(path.join("voice")).unwrap();
    fs::create_dir_all(path.join("build")).unwrap();
    let takes = case.takes.as_object().unwrap();
    for (k, (key, take)) in takes.iter().enumerate() {
        let sound = speech(take["text"].as_str().unwrap(), k, case.rate);
        fs::write(path.join(format!("voice/{key}.wav")), sound).unwrap();
    }
    fs::write(path.join("voice/takes.json"), case.takes.to_string()).unwrap();
    fs::write(path.join("build/lines.json"), json!(takes.keys().collect::<Vec<_>>()).to_string()).unwrap();
    fs::write(path.join("video.json"), case.video.to_string()).unwrap();
    folder
}

#[test]
fn voices_are_joined_the_same_way() {
    for case in &CASES.voices {
        let folder = video(case);
        let (duration, sentences) = build_voice(folder.path(), case.silent).unwrap();
        assert_eq!(duration, case.duration);
        assert_eq!(serde_json::to_value(sentences).unwrap(), case.sentences);
        let times: Value = serde_json::from_slice(&fs::read(folder.path().join("build/data.json")).unwrap()).unwrap();
        assert_eq!(times["pace"].as_f64(), case.pace);
        let voice = Wav::read(&folder.path().join("build/voice.wav")).unwrap();
        assert_eq!(voice.samples.len(), case.samples);
        for (a, b) in voice.samples.iter().step_by(CASES.every).zip(&case.sound) {
            assert!(a.abs_diff(*b) <= 1, "{a} and {b}");
        }
    }
}

#[test]
fn a_voice_that_does_not_fit_the_script_is_refused() {
    let case = &CASES.voices[0];
    let folder = video(case);
    let mut changed = case.video.clone();
    changed["scenes"][0]["lines"][0] = "Something else.".into();
    fs::write(folder.path().join("video.json"), changed.to_string()).unwrap();
    assert!(matches!(build_voice(folder.path(), false), Err(crate::Error::ScriptChanged)));
    changed["scenes"][0]["lines"][0] = "Tea — a leaf.".into();
    fs::write(folder.path().join("video.json"), changed.to_string()).unwrap();
    assert!(matches!(build_voice(folder.path(), true), Err(crate::Error::LongDash(1))));
}

#[test]
fn effects_are_read_the_same_way() {
    let catalogue = Catalogue::read(sounds()).unwrap();
    // newer shipped sounds are appended after the recorded baseline catalogue
    assert!(catalogue.guide().starts_with(&CASES.guide));
    // the lists of older videos have the old names
    assert_eq!(catalogue.get("da-roi").unwrap().name, catalogue.get("stone-drop").unwrap().name);
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("clip-mine-1.wav"), "x").unwrap();
    for case in &CASES.effects {
        let found = PageSounds::read(&case.page, 12.5, folder.path(), &catalogue);
        assert_eq!(found.problems, case.problems, "{}", case.page);
        assert_eq!(serde_json::to_value(found.sounds).unwrap(), case.sounds, "{}", case.page);
    }
    let broken = PageSounds::read("<script id='sound-effects'>[</script>", 9.0, folder.path(), &catalogue);
    assert!(broken.sounds.is_empty() && broken.problems.len() == 1);
}

#[test]
fn every_shipped_sound_loads_and_decodes_cleanly() {
    let dir = sounds();
    let catalogue = Catalogue::read(dir).unwrap();
    let all = catalogue.sounds();
    assert!(all.len() >= 74, "expected curated UI/motion sounds in catalogue");
    let stop = Stop::default();
    let empty_build = tempfile::tempdir().unwrap();
    let mut seen = std::collections::HashSet::new();
    for sound in all {
        assert!(seen.insert(sound.name.as_str()), "duplicate sound {}", sound.name);
        assert!(!sound.about.is_empty(), "missing description for {}", sound.name);
        let file = dir.join("audio").join(format!("{}.flac", sound.name));
        assert!(file.is_file(), "missing audio file {}", file.display());
        let decoded = crate::program::decode(&stop, &file, &[], (1, RATE as u32), None)
            .unwrap_or_else(|e| panic!("failed to decode {}: {e}", sound.name));
        assert!(!decoded.is_empty(), "empty audio for {}", sound.name);
        let actual_dur = decoded.len() as f64 / RATE;
        let listed_dur = sound.duration.as_f64().expect("numeric duration");
        assert!(
            (actual_dur - listed_dur).abs() <= 0.03,
            "{}: listed duration {listed_dur} vs decoded {actual_dur:.3}",
            sound.name
        );
        if sound.ambient {
            assert_eq!(sound.peak_at, 0.0, "ambient sound {} should have peak_at 0.0", sound.name);
        } else {
            assert!(
                (0.0..=actual_dur + 0.01).contains(&sound.peak_at),
                "{}: peak_at {} outside 0..={actual_dur:.3}",
                sound.name,
                sound.peak_at
            );
        }
        let block = if sound.ambient {
            format!(
                r#"<script type="application/json" id="sound-effects">[{{"t": 1.0, "until": 4.0, "name": "{}", "volume": 0.4}}]</script>"#,
                sound.name
            )
        } else {
            format!(
                r#"<script type="application/json" id="sound-effects">[{{"t": 1.0, "name": "{}", "volume": 0.5}}]</script>"#,
                sound.name
            )
        };
        let parsed = PageSounds::read(&block, 10.0, empty_build.path(), &catalogue);
        assert!(parsed.problems.is_empty() && parsed.sounds.len() == 1, "{}: {:?}", sound.name, parsed.problems);
    }
}

/// How loud a stretch of a file is, 0 to 1.
fn level(file: &Path, from: f64, to: f64) -> f64 {
    let sound = Wav::read(file).unwrap();
    let at = |seconds: f64| (seconds * RATE) as usize * sound.channels;
    let part = &sound.samples[at(from)..at(to)];
    (part.iter().map(|s| (f64::from(*s) / 32768.0).powi(2)).sum::<f64>() / part.len() as f64).sqrt()
}

#[test]
fn everything_ends_up_in_the_mix() {
    let folder = video(&CASES.voices[0]);
    let path = folder.path();
    let build = path.join("build");
    let (duration, _) = build_voice(path, false).unwrap();
    write_stereo(&build.join("clip-mine.wav"), &vec![[0.4, 0.4]; 48_000]).unwrap();
    let list = json!([
        {"t": 0.05, "name": "da-roi", "volume": 0.6},
        {"t": 4.0, "clip": "mine", "volume": 0.5},
        {"t": 6.0, "name": "rung-dat", "volume": 0.5, "until": 9.0},
    ]);
    replace(&build.join("effects.json"), list.to_string().as_bytes()).unwrap();
    let job = Mix { video: path.to_owned(), sounds: sounds().to_owned() };
    mix(&job, &Stop::default()).unwrap();
    let noises = build.join("fx.wav");
    assert!((level(&noises, 4.2, 4.8) - 0.2).abs() < 0.001);
    assert!(level(&noises, 5.2, 5.8) < 0.001 && level(&noises, 7.0, 8.0) > 0.005);
    let whole = Wav::read(&build.join("mix.wav")).unwrap();
    assert_eq!((whole.channels, whole.rate), (2, 48_000));
    assert!((whole.samples.len() as f64 / 2.0 / RATE - duration).abs() < 0.05);
    assert!(!build.join("mix.new.wav").exists());

    // the same video always gets the same sound, also when the computer is busy
    let before = fs::read(build.join("mix.wav")).unwrap();
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                let copy = tempfile::tempdir().unwrap();
                fs::create_dir(copy.path().join("build")).unwrap();
                fs::copy(path.join("video.json"), copy.path().join("video.json")).unwrap();
                for name in ["voice.wav", "data.json", "effects.json", "clip-mine.wav"] {
                    fs::copy(build.join(name), copy.path().join("build").join(name)).unwrap();
                }
                mix(&Mix { video: copy.path().to_owned(), ..job.clone() }, &Stop::default()).unwrap();
                assert!(fs::read(copy.path().join("build/mix.wav")).unwrap() == before, "another mix");
            });
        }
    });

    // stopped work leaves the old mix as it was
    let stop = Stop::default();
    stop.stop();
    assert!(matches!(mix(&job, &stop), Err(crate::Error::Program(takeworks_programs::Error::Stopped))));
    assert_eq!(fs::read(build.join("mix.wav")).unwrap(), before);
}
