//! Puts voice, music and effects together.

use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use takeworks_programs::{Run, arguments};

use crate::{
    Catalogue, Effect, Error, RATE, Result, Stop,
    beat::{BEAT, Beats, beat_music},
    drone::drone,
    effects, own_song,
    program::{decode, samples},
    random::Random,
    reverb::reverb,
    score::compose,
    signal::{Stereo, loudness, ramp},
    stems::SPACIOUS_VOICE,
    voice::{Settings, read_json},
    wav::{Wav, replace, write_stereo},
};

/// The voice is made a little steadier, and the music steps back while somebody speaks. .44 keeps the
/// music as loud as it was when both sides were mixed into one. All three sounds go on in silence: when
/// one of them ends, ffmpeg drops what is still waiting, another amount each time.
const TOGETHER: &str = "[0]highpass=f=75,acompressor=threshold=-20dB:ratio=2.5:attack=8:release=120,apad,asplit[m][k];[m]aformat=channel_layouts=stereo[v];[1]volume=.44,apad[b];[b][k]sidechaincompress=threshold=.03:ratio=2.5:attack=30:release=450[bd];[2]apad[f];[v][bd][f]amix=inputs=3:normalize=0,aformat=channel_layouts=stereo,aresample=48000";
/// The loudness that video sites ask for.
const LOUDNESS: &str = "loudnorm=I=-14:TP=-1.5:LRA=11";
/// The user's own music, as loud as the app's.
const MUSIC_LEVEL: f64 = 0.12;

/// What to mix.
#[derive(Debug, Clone)]
pub struct Mix {
    /// The folder of the video.
    pub video: PathBuf,
    /// The sounds that ship with the app: the folder with `catalogue.json`.
    pub sounds: PathBuf,
}

/// What the mix needs to know of `data.json`.
#[derive(Deserialize)]
struct Times {
    duration: f64,
    #[serde(default)]
    pace: Option<f64>,
    timeline: Vec<SceneTime>,
}

#[derive(Deserialize)]
struct SceneTime {
    start: f64,
}

/// Mixes the sound of a video into `build/mix.wav`. The parts stay next to it for the edit package.
pub fn mix(Mix { video, sounds }: &Mix, stop: &Stop) -> Result<()> {
    let build = video.join("build");
    let settings = Settings::read(video)?;
    let times: Times = read_json(&build.join("data.json"))?;
    let duration = times.duration;
    if !(0.0..=4.0 * 3600.0).contains(&duration) {
        return Err(Error::bad_file("data.json", "the length makes no sense"));
    }
    let last_sentence = times.timeline.last().map_or(0.0, |scene| scene.start);
    let count = (duration * RATE) as usize;
    let mut random = Random::new(5);

    // always made: the other music takes its loudness, or goes on in its row of random numbers
    let mut music = drone(duration, &mut random, stop)?;
    let song = || -> Result<_> {
        let song: own_song::SongInVideo = read_json(&video.join("music/song.json"))?;
        Ok((video.join("music/song.m4a"), song))
    };
    if settings.follows_beat() {
        let ended = end_of_voice(&build.join("voice.wav"))?.unwrap_or(duration - settings.silence_after());
        let song = if settings.has_own_song() { Some(song()?) } else { None };
        let beat = song.as_ref().map_or(BEAT, |(_, song)| song.visible_beat);
        let is_on_grid = times.pace.is_some_and(|pace| pace > 0.0);
        let beats = Beats::plan((last_sentence, ended), duration, is_on_grid, beat);
        music = match &song {
            Some((file, song)) => own_song::with_drop(file, song, duration, &beats, stop)?,
            None => beat_music(duration, &beats, &mut random, stop)?,
        };
        replace(&build.join("beats.json"), takeworks_video::json::spaced(&beats).as_bytes())?;
    } else if settings.has_own_song() {
        let (file, song) = song()?;
        music = own_song::even(&file, &song, duration, stop)?;
    } else if let Some(score) = &settings.score {
        let written = compose(duration, score, stop)?;
        let gain = (loudness(&music) / loudness(&written).max(1e-9)).min(0.6);
        music = written.into_iter().map(|sample| sample.map(|s| s * gain)).collect();
    }
    music.resize(count, [0.0; 2]);

    let mut noises = vec![[0.0; 2]; count];
    if let Some(list) = effects::chosen(&build.join("effects.json"))? {
        place(&list, (&mut music, &mut noises), &build, sounds, stop)?;
    }
    write_stereo(&build.join("bed.wav"), &music)?;
    write_stereo(&build.join("fx.wav"), &noises)?;

    let mut voice = build.join("voice.wav");
    if let Some(level) = settings.reverb {
        let spacious = build.join(format!("{SPACIOUS_VOICE}.wav"));
        write_stereo(&spacious, &in_a_big_room(&voice, count, last_sentence, level, stop)?)?;
        voice = spacious;
    }
    join(&build, &voice, stop)
}

/// The second at which nobody speaks any more.
fn end_of_voice(file: &Path) -> Result<Option<f64>> {
    let voice = Wav::read(file)?;
    let last = voice.frames().collect::<Vec<_>>().iter().rposition(|frame| frame.iter().any(|s| *s > 400 || *s < -400));
    Ok(last.map(|last| last as f64 / f64::from(voice.rate)))
}

/// The voice with more bass and a room around it. The last sentence has a bit more of the room.
fn in_a_big_room(voice: &Path, count: usize, last_sentence: f64, level: f64, stop: &Stop) -> Result<Stereo> {
    let mut dry = Wav::read(voice)?.mono();
    dry.resize(count, 0.0);
    let raw: Vec<u8> = dry.iter().flat_map(|sample| (*sample as f32).to_le_bytes()).collect();
    let rate = (RATE as u32).to_string();
    let words = arguments![
        "-v",
        "error",
        "-f",
        "f32le",
        "-ar",
        rate,
        "-ac",
        "1",
        "-i",
        "-",
        "-af",
        "bass=g=3.5:f=130",
        "-f",
        "f32le",
        "-"
    ];
    let warm = samples(&Run::ffmpeg(words).input(raw).wait(stop)?.output);
    let more = 10_f64.powf(3.0 / 20.0);
    let sent = warm
        .iter()
        .enumerate()
        .map(|(i, sample)| f64::from(*sample) * if i as f64 / RATE >= last_sentence - 0.05 { more } else { 1.0 });
    let room = reverb(&sent.collect::<Vec<_>>());
    let level = 10_f64.powf(level / 20.0);
    Ok(room.iter().zip(warm).map(|(room, dry)| room.map(|room| f64::from(dry) + room * level)).collect())
}

/// Puts the effects where they belong.
fn place(
    list: &[Effect],
    (music, noises): (&mut Stereo, &mut Stereo),
    build: &Path,
    sounds: &Path,
    stop: &Stop,
) -> Result<()> {
    let catalogue = Catalogue::read(sounds)?;
    let count = noises.len();
    let mut read: HashMap<&str, Vec<f32>> = HashMap::new();
    for effect in list {
        match effect {
            Effect::Clip { t, clip, volume, music: is_music, until } => {
                let sound = decode(stop, &build.join(format!("clip-{clip}.wav")), &[], (2, RATE as u32), None)?;
                let sound: Stereo = sound.as_chunks::<2>().0.iter().map(|sample| sample.map(f64::from)).collect();
                let start = ((t * RATE) as usize).min(count);
                let room = until.map_or(count, |until| ((until * RATE) as usize).min(count)).saturating_sub(start);
                if *is_music {
                    let level = MUSIC_LEVEL / loudness(&sound).max(1e-4) * volume / 0.8;
                    let mut whole: Stereo = sound.iter().copied().cycle().take(room).collect();
                    whole.iter_mut().flatten().for_each(|sample| *sample *= level);
                    soften_ends(&mut whole, 1.2);
                    music.fill([0.0; 2]);
                    music[start..].iter_mut().zip(whole).for_each(|(to, sample)| *to = sample);
                } else {
                    let mut sound = sound;
                    sound.truncate(room);
                    soften_ends(&mut sound, 0.03);
                    for (to, sample) in noises[start..].iter_mut().zip(sound) {
                        to[0] += sample[0] * volume;
                        to[1] += sample[1] * volume;
                    }
                }
            }
            Effect::Shipped { t, name, volume, until } => {
                let Some(about) = catalogue.get(name) else {
                    return Err(Error::bad_file("effects.json", format!("no sound named {name}")));
                };
                if !read.contains_key(name.as_str()) {
                    let file = sounds.join("audio").join(format!("{}.flac", about.name));
                    read.insert(name, decode(stop, &file, &[], (1, RATE as u32), None)?);
                }
                let mut sound: Vec<f64> = read[name.as_str()].iter().map(|sample| f64::from(*sample)).collect();
                if let Some(until) = until.filter(|_| about.ambient) {
                    let length = ((until - t) * RATE).max(0.0) as usize;
                    sound = sound.iter().copied().cycle().take(length).collect();
                    let fade = ((0.5 * RATE) as usize).min(length / 3);
                    sound.iter_mut().zip(ramp(0.0, 1.0, fade)).for_each(|(sample, gain)| *sample *= gain * gain);
                    sound.iter_mut().rev().zip(ramp(0.0, 1.0, fade)).for_each(|(sample, gain)| *sample *= gain * gain);
                }
                let start = ((t - about.peak_at) * RATE) as i64;
                let skipped = usize::try_from(-start).unwrap_or(0);
                let start = usize::try_from(start).unwrap_or(0).min(count);
                for (to, sample) in noises[start..].iter_mut().zip(sound.iter().skip(skipped)) {
                    to[0] += sample * volume;
                    to[1] += sample * volume;
                }
            }
        }
    }
    let fade = ((0.4 * RATE) as usize).min(count);
    noises.iter_mut().rev().zip(ramp(0.0, 1.0, fade)).for_each(|(sample, gain)| *sample = sample.map(|s| s * gain));
    Ok(())
}

/// Fades the end over `seconds`, and the start over at most a hundredth of a second.
fn soften_ends(sound: &mut Stereo, seconds: f64) {
    let fade = ((seconds * RATE) as usize).min(sound.len() / 3).max(1);
    if fade > 1 {
        sound.iter_mut().rev().zip(ramp(0.0, 1.0, fade)).for_each(|(sample, gain)| *sample = sample.map(|s| s * gain));
    }
    sound.iter_mut().zip(ramp(0.0, 1.0, fade.min(480))).for_each(|(sample, gain)| *sample = sample.map(|s| s * gain));
}

/// The last step: one file, at the loudness video sites ask for.
pub(crate) fn join(build: &Path, voice: &Path, stop: &Stop) -> Result<()> {
    let together = build.join("pre.wav");
    let (music, noises) = (build.join("bed.wav"), build.join("fx.wav"));
    let mut length = 0;
    for file in [voice, &music, &noises] {
        let sound = Wav::read(file)?;
        length = length.max((sound.frames().count() as f64 * RATE / f64::from(sound.rate)).ceil() as usize);
    }
    let filter = format!("{TOGETHER},atrim=end_sample={length}[o]");
    let mut words = arguments!["-i", voice, "-i", music, "-i", noises, "-filter_complex", filter];
    words.extend(arguments!["-map", "[o]", "-ar", "48000", &together]);
    Run::ffmpeg(words).wait(stop)?;
    level(arguments!["-i", &together], "", &build.join("mix.wav"), stop)
}

/// Brings a sound to the loudness video sites ask for. `input`: what `ffmpeg` needs to read it.
/// `first`: filters that come before, each with a comma after it.
pub(crate) fn level(input: Vec<OsString>, first: &str, target: &Path, stop: &Stop) -> Result<()> {
    let measured = measure(input.clone(), first, target, stop)?;
    level_measured(input, first, &measured, target, stop)
}

/// How loud a sound is, as `loudnorm` says it.
pub(crate) fn measure(
    input: Vec<OsString>,
    first: &str,
    target: &Path,
    stop: &Stop,
) -> Result<HashMap<String, String>> {
    let measure = format!("{first}{LOUDNESS}:print_format=json");
    let printed =
        Run::ffmpeg([arguments!["-v", "info"], input, arguments!["-af", measure, "-f", "null", "-"]].concat())
            .wait(stop)?
            .errors;
    let measured: Option<HashMap<String, String>> =
        printed.rfind('{').zip(printed.rfind('}')).and_then(|(a, b)| serde_json::from_str(printed.get(a..=b)?).ok());
    measured.ok_or_else(|| Error::bad_file(target, "its loudness could not be measured"))
}

pub(crate) fn level_measured(
    input: Vec<OsString>,
    first: &str,
    measured: &HashMap<String, String>,
    target: &Path,
    stop: &Stop,
) -> Result<()> {
    let value = |name: &str| measured.get(name).map_or("0", String::as_str);
    let filters = format!(
        "{first}{LOUDNESS}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}",
        value("input_i"),
        value("input_tp"),
        value("input_lra"),
        value("input_thresh"),
        value("target_offset"),
    );
    adjust(input, &filters, target, stop)
}

/// Writes a sound with these filters.
pub(crate) fn adjust(input: Vec<OsString>, filters: &str, target: &Path, stop: &Stop) -> Result<()> {
    // stopped work must not leave half a file where the old mix was
    let new = target.with_extension("new.wav");
    Run::ffmpeg([input, arguments!["-af", filters, "-ar", "48000", &new]].concat()).wait(stop)?;
    Ok(std::fs::rename(new, target)?)
}
