//! The sound of clips that are played faster or slower. A voice stays as high as it is, which takes a moment, so what
//! is needed of it is made once and kept.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
    time::{Duration, SystemTime},
};

use takeworks_programs::{Run, Stop, arguments};
use takeworks_timeline::{ClearVoice, Crossing, FPS, Placed, Speed, Timeline};

use super::{clear_voice::source_stem, hand_export::crossing_sound};
use crate::Result;

/// These sounds start and end at whole minutes, so that a small cut needs no new one.
const PIECE: u32 = 60 * FPS;
/// Samples of one channel for each picture.
const SAMPLES: u32 = 48_000 / FPS;
/// How long one that nothing uses any more is kept for undo.
const KEPT: Duration = Duration::from_secs(3600);

/// A stretch of the sound of a clip at a speed. Places are pictures as they are played.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sped {
    clip: String,
    speed: Speed,
    /// Its first picture.
    pub first: u32,
    /// The picture after its last one.
    last: u32,
}

/// The sounds that a timeline needs at another speed. All parts of a clip at one speed share one, so that a split is
/// not heard.
pub(super) struct AllSped<'a>(HashMap<(&'a str, ClearVoice, u32), Sped>);

impl<'a> AllSped<'a> {
    pub(super) fn of(placed: &[Placed<'a>], crossings: &[Crossing<'a>], end: u32) -> Self {
        let mut all: HashMap<(&str, ClearVoice, u32), Sped> = HashMap::new();
        for part in placed.iter().filter(|part| part.is_heard() && !part.item.speed.is_usual()) {
            let (clip, speed) = (part.media.clip.as_str(), part.item.speed);
            let voice = if part.media.can_clear_voice() { part.item.clear_voice } else { ClearVoice::Off };
            let span = crossing_sound(part, crossings, end);
            let first = part.item.from.saturating_sub(span.ext_in) / PIECE * PIECE;
            let last = (part.item.from + part.moving() + span.ext_out).div_ceil(PIECE) * PIECE;
            let last = last.min(part.item.frames_of(part.media));
            all.entry((clip, voice, speed.percent()))
                .and_modify(|sped| (sped.first, sped.last) = (sped.first.min(first), sped.last.max(last)))
                .or_insert_with(|| Sped { clip: source_stem(clip, voice), speed, first, last });
        }
        Self(all)
    }

    /// The one for this part, when it is not played as it was recorded.
    pub(super) fn get(&self, part: &Placed<'a>) -> Option<&Sped> {
        let voice = if part.media.can_clear_voice() { part.item.clear_voice } else { ClearVoice::Off };
        self.0.get(&(part.media.clip.as_str(), voice, part.item.speed.percent()))
    }
}

impl Sped {
    pub(super) fn file(&self, build: &Path) -> PathBuf {
        // no clip has this sign in its name
        build.join(format!("clip-{}@{}-{}-{}.wav", self.clip, self.speed.percent(), self.first, self.last))
    }

    fn make(&self, build: &Path, stop: &Stop) -> Result<()> {
        let (source, target) = (build.join(format!("clip-{}.wav", self.clip)), self.file(build));
        let changed = |file: &Path| fs::metadata(file).and_then(|about| about.modified()).ok();
        let Some(source_changed) = changed(&source) else { return Ok(()) };
        if changed(&target).is_some_and(|made| made >= source_changed) {
            return Ok(());
        }
        // a program that outlived the app must not write into this one
        let draft = target.with_extension(format!("{}.part.wav", std::process::id()));
        // what is heard comes a little too early out of the filter, so it starts reading before the place
        let times = self.speed.times();
        let from = f64::from(self.first) * times / f64::from(FPS) - early(times) * times;
        let wait = (-from / times * 1000.0).max(0.0);
        let samples = u64::from(self.last - self.first) * u64::from(SAMPLES);
        let filter = format!("{},adelay={wait:.1}:all=1,apad,atrim=end_sample={samples}", tempo(times));
        let words =
            arguments!["-ss", format!("{:.5}", from.max(0.0)), "-i", source, "-af", filter, "-c:a", "pcm_s16le"];
        let words = [words, arguments!["-ar", "48000", "-ac", "2", &draft]].concat();
        Run::ffmpeg(words).patience(Duration::from_secs(600)).wait(stop)?;
        Ok(fs::rename(draft, target)?)
    }
}

/// One step does at most twice or half the speed, because beyond that it leaves out sound instead of mixing it.
fn tempo(times: f64) -> String {
    if (0.5..=2.0).contains(&times) {
        return format!("atempo={times:.6}");
    }
    let step = times.sqrt();
    format!("atempo={step:.8},atempo={step:.8}")
}

/// By how many seconds the middle of a sound comes too early at this speed, measured with beeps.
fn early(times: f64) -> f64 {
    let one = |step: f64| if step < 1.0 { 0.0095 / step } else { 0.005 };
    if (0.5..=2.0).contains(&times) {
        return one(times);
    }
    // the second step stretches what the first one did
    let step = times.sqrt();
    one(step) / step + one(step)
}

/// Makes the sounds this timeline needs and does not have yet.
pub(super) fn make_sped(timeline: &Timeline, folder: &Path, stop: &Stop) -> Result<()> {
    /// The window asks for the same sound more than once.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let placed = timeline.placed();
    let crossings = timeline.crossings();
    let all = AllSped::of(&placed, &crossings, timeline.frames());
    if all.0.is_empty() {
        return Ok(());
    }
    let build = folder.join("build");
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
    for sped in all.0.values() {
        sped.make(&build, stop)?;
    }
    let needed: Vec<PathBuf> = all.0.values().map(|sped| sped.file(&build)).collect();
    remove_old(&build, &needed);
    Ok(())
}

/// Every speed that was tried leaves a file. One that cannot be removed now is removed the next time.
fn remove_old(build: &Path, needed: &[PathBuf]) {
    let Ok(files) = fs::read_dir(build) else { return };
    for file in files.flatten() {
        let (name, path) = (file.file_name(), file.path());
        let name = name.to_string_lossy();
        let is_sped = name.starts_with("clip-") && name.contains('@') && name.ends_with(".wav");
        let made = file.metadata().and_then(|about| about.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if is_sped && !needed.contains(&path) && made.elapsed().is_ok_and(|age| age > KEPT) {
            let _ = fs::remove_file(path);
        }
    }
}
