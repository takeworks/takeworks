//! Cached clearer-voice audio files for timeline clips and user recordings.
//!
//! Each `(clip, strength)` pair is processed once into `build/clip-<clip>~voice-v<N>-<strength>.wav`,
//! shared by both preview playback and final export. The original clip WAV is never modified.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, atomic::Ordering},
    time::{Duration, SystemTime},
};

use serde_json::{Value, json};
use takeworks_programs::Stop;
use takeworks_sound::{VoiceStrength, clear_voice, is_mostly_music};
use takeworks_timeline::{ClearVoice, Timeline};

use super::Maker;
use crate::{Result, work::busy};

/// How long an unused clearer-voice file is kept on disk for instant undo/redo.
const KEPT: Duration = Duration::from_secs(3600);
/// Marker separating the clip name from the voice-clarity suffix. Clip names never contain `~`.
const TAG: &str = "~voice-";
/// Cache format version; bumped whenever filter parameters change so stale cached WAVs are never reused.
const VERSION: u32 = 3;

/// The clip stem for a part, including its versioned voice-clarity suffix when enabled.
/// Speed processing reads from this stem so denoising runs at original pitch before `atempo`.
pub(super) fn source_stem(clip: &str, voice: ClearVoice) -> String {
    if voice.is_off() { clip.to_owned() } else { format!("{clip}{TAG}v{VERSION}-{}", voice.name()) }
}

/// Path to the cached WAV for `(clip, voice)` inside `build`.
pub(super) fn source_file(build: &Path, clip: &str, voice: ClearVoice) -> PathBuf {
    build.join(format!("clip-{}.wav", source_stem(clip, voice)))
}

fn strength(voice: ClearVoice) -> Option<VoiceStrength> {
    match voice {
        ClearVoice::Off => None,
        ClearVoice::Light => Some(VoiceStrength::Light),
        ClearVoice::Normal => Some(VoiceStrength::Normal),
        ClearVoice::Strong => Some(VoiceStrength::Strong),
    }
}

fn modified(file: &Path) -> Option<SystemTime> {
    fs::metadata(file).and_then(|about| about.modified()).ok()
}

/// Whether the cached cleared WAV already exists and is at least as new as its source WAV.
pub(super) fn is_fresh(build: &Path, clip: &str, voice: ClearVoice) -> bool {
    if voice.is_off() {
        return true;
    }
    let source = build.join(format!("clip-{clip}.wav"));
    let target = source_file(build, clip, voice);
    modified(&source).zip(modified(&target)).is_some_and(|(src, dst)| dst >= src)
}

/// One mutex per target file so concurrent preview and background pre-warming never run ffmpeg twice for the same file.
fn lock_for(target: &Path) -> Arc<Mutex<()>> {
    static LOCKS: Mutex<Option<HashMap<PathBuf, Arc<Mutex<()>>>>> = Mutex::new(None);
    let mut map = LOCKS.lock().unwrap_or_else(PoisonError::into_inner);
    map.get_or_insert_with(HashMap::new).entry(target.to_path_buf()).or_default().clone()
}

/// Unique `(clip, voice)` pairs currently needed by `timeline`.
fn needed(timeline: &Timeline) -> Vec<(String, ClearVoice)> {
    let mut seen = BTreeSet::new();
    let mut list = Vec::new();
    for part in timeline.placed() {
        let voice = part.item.clear_voice;
        if !part.is_heard() || voice.is_off() || !part.media.can_clear_voice() {
            continue;
        }
        let key = (part.media.clip.clone(), voice.name());
        if seen.insert(key) {
            list.push((part.media.clip.clone(), voice));
        }
    }
    list
}

/// Produces one cleared WAV if its source exists and the cache is missing or stale.
fn make_one(build: &Path, clip: &str, voice: ClearVoice, stop: &Stop) -> Result<()> {
    let Some(level) = strength(voice) else { return Ok(()) };
    let source = build.join(format!("clip-{clip}.wav"));
    let target = source_file(build, clip, voice);
    let lock = lock_for(&target);
    let _guard = lock.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(src_time) = modified(&source) else { return Ok(()) };
    if modified(&target).is_some_and(|dst_time| dst_time >= src_time) {
        return Ok(());
    }
    clear_voice(&source, &target, level, stop)?;
    Ok(())
}

/// Ensures every clearer-voice file needed by `timeline` exists on disk, then cleans up old unused ones.
pub(super) fn make_clear_voice(timeline: &Timeline, folder: &Path, stop: &Stop) -> Result<()> {
    let pairs = needed(timeline);
    if pairs.is_empty() {
        return Ok(());
    }
    let build = folder.join("build");
    for (clip, voice) in &pairs {
        make_one(&build, clip, *voice, stop)?;
    }
    let keep: Vec<PathBuf> = pairs.iter().map(|(clip, voice)| source_file(&build, clip, *voice)).collect();
    remove_old(&build, &keep);
    Ok(())
}

/// Removes unused clearer-voice files older than [`KEPT`].
fn remove_old(build: &Path, keep: &[PathBuf]) {
    let Ok(files) = fs::read_dir(build) else { return };
    for file in files.flatten() {
        let (name, path) = (file.file_name(), file.path());
        let name = name.to_string_lossy();
        let is_voice = name.starts_with("clip-") && name.contains(TAG) && !name.contains('@') && name.ends_with(".wav");
        let made = file.metadata().and_then(|about| about.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        if is_voice && !keep.contains(&path) && made.elapsed().is_ok_and(|age| age > KEPT) {
            let _ = fs::remove_file(path);
        }
    }
}

/// Cached mostly-music classification keyed by `(source WAV path, mtime)` so `Maker::view()` stays fast.
fn is_clip_mostly_music(build: &Path, clip: &str) -> bool {
    static CACHE: Mutex<Option<HashMap<PathBuf, (SystemTime, bool)>>> = Mutex::new(None);
    let source = build.join(format!("clip-{clip}.wav"));
    let Some(mtime) = modified(&source) else { return false };
    {
        let cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((saved, result)) = cache.as_ref().and_then(|map| map.get(&source))
            && *saved == mtime
        {
            return *result;
        }
    }
    let result = is_mostly_music(&source).unwrap_or(false);
    let mut cache = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    cache.get_or_insert_with(HashMap::new).insert(source, (mtime, result));
    result
}

impl Maker {
    /// Clears remembered failures so a user or agent timeline edit retries clearer-voice once.
    pub(super) fn reset_failed_clear_voice(&self) {
        self.production.failed_clear_voice.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Pre-computes clearer-voice audio in the background so the user can keep editing uninterrupted.
    pub(super) fn start_clear_voice(&self) {
        if self.next_clear_voice().is_none() || self.production.is_clearing_voice.swap(true, Ordering::SeqCst) {
            return;
        }
        let maker = self.clone();
        tokio::spawn(async move {
            maker.clear_voice_all().await;
        });
    }

    async fn clear_voice_all(&self) {
        loop {
            while let Some((clip, voice)) = self.next_clear_voice() {
                let build = self.production.folder().join("build");
                let clip_run = clip.clone();
                let ran = busy(move |stop| make_one(&build, &clip_run, voice, stop)).await;
                if let Err(e) = ran {
                    takeworks_video::diagnostic!("clearer voice failed: {e:?}");
                    self.production
                        .failed_clear_voice
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert((clip, voice.name()));
                }
                // Notify windows so status clears or shows the failure, and any waiting player refreshes.
                self.production.change(|_| ());
            }
            self.production.is_clearing_voice.store(false, Ordering::SeqCst);
            if self.next_clear_voice().is_none() || self.production.is_clearing_voice.swap(true, Ordering::SeqCst) {
                return;
            }
        }
    }

    /// Next needed `(clip, voice)` whose source WAV is ready on disk, has not failed since the last edit,
    /// and whose cleared WAV is not yet fresh.
    fn next_clear_voice(&self) -> Option<(String, ClearVoice)> {
        let build = self.production.folder().join("build");
        let timeline = self.drawn_timeline().or_else(|| self.production.read(|v| v.timeline.known().cloned()))?;
        let failed = self.production.failed_clear_voice.lock().unwrap_or_else(PoisonError::into_inner).clone();
        needed(&timeline).into_iter().find(|(clip, voice)| {
            !failed.contains(&(clip.clone(), voice.name()))
                && build.join(format!("clip-{clip}.wav")).is_file()
                && !is_fresh(&build, clip, *voice)
        })
    }

    /// Status of clearer-voice processing for the Studio UI: whether work is running, which pairs are ready
    /// or failed, and which eligible clips look mostly like music.
    pub(super) fn voice_clear_view(&self, timeline: &Timeline) -> Value {
        let build = self.production.folder().join("build");
        let pairs = needed(timeline);
        let failed_set = self.production.failed_clear_voice.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let mut ready = Vec::new();
        let mut failed = Vec::new();
        let mut pending = false;
        for (clip, voice) in pairs {
            let key = format!("{clip}:{}", voice.name());
            if is_fresh(&build, &clip, voice) {
                ready.push(key);
            } else if failed_set.contains(&(clip.clone(), voice.name())) {
                failed.push(key);
            } else if build.join(format!("clip-{clip}.wav")).is_file() {
                pending = true;
            }
        }
        let mut seen = BTreeSet::new();
        let mut mostly_music = Vec::new();
        for part in timeline.placed() {
            if part.media.can_clear_voice()
                && seen.insert(part.media.clip.as_str())
                && is_clip_mostly_music(&build, &part.media.clip)
            {
                mostly_music.push(part.media.clip.clone());
            }
        }
        mostly_music.sort();
        let running = pending || self.production.is_clearing_voice.load(Ordering::SeqCst);
        json!({ "running": running, "ready": ready, "failed": failed, "mostly_music": mostly_music })
    }
}

#[cfg(test)]
mod tests {
    use takeworks_programs::{Run, arguments};
    use takeworks_timeline::{Item, Media};

    use super::*;
    use crate::{maker::ByHand, testing::desk};

    #[test]
    fn caches_mostly_music_per_clip() {
        let home = tempfile::tempdir().unwrap();
        let build = home.path().join("build");
        fs::create_dir_all(&build).unwrap();
        let stop = Stop::default();
        let song = build.join("clip-song-1.wav");
        let expr = "aevalsrc='0.12*(sin(2*PI*261.6*t)+sin(2*PI*329.6*t)+sin(2*PI*392*t)+0.5*sin(2*PI*523.2*t))*(0.75+0.25*sin(2*PI*0.6*t))':s=48000:d=8";
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", expr, "-ac", "2", "-c:a", "pcm_s16le", &song]).wait(&stop).unwrap();
        assert!(is_clip_mostly_music(&build, "song-1"));
        assert!(is_clip_mostly_music(&build, "song-1"));
        assert!(!is_clip_mostly_music(&build, "missing-1"));
    }

    #[test]
    fn versioned_cache_ignores_older_unversioned_files() {
        let home = tempfile::tempdir().unwrap();
        let build = home.path().join("build");
        fs::create_dir_all(&build).unwrap();
        let source = build.join("clip-talk.wav");
        let old = build.join("clip-talk~voice-normal.wav");
        fs::write(&source, b"src").unwrap();
        fs::write(&old, b"old-cache").unwrap();
        let current = source_file(&build, "talk", ClearVoice::Normal);
        assert_ne!(current, old);
        assert!(current.to_string_lossy().contains(&format!("~voice-v{VERSION}-normal.wav")));
        assert!(!is_fresh(&build, "talk", ClearVoice::Normal));
    }

    #[tokio::test]
    async fn failed_clear_voice_tries_once_and_waits_for_change() {
        let home = tempfile::tempdir().unwrap();
        let desk = Arc::new(desk(home.path()));
        let maker = desk.create_by_hand(ByHand::default()).await.unwrap();
        let build = maker.production.folder().join("build");
        fs::create_dir_all(&build).unwrap();
        // Corrupt WAV causes clear_voice to fail immediately.
        fs::write(build.join("clip-bad.wav"), b"not a wav file").unwrap();

        let timeline = Timeline {
            media: vec![Media {
                id: "m1".into(),
                clip: "bad".into(),
                footage: "f-1".into(),
                frames: 90,
                sound: true,
                ..Media::default()
            }],
            items: vec![Item {
                id: "i1".into(),
                media: "m1".into(),
                from: 0,
                length: 90,
                clear_voice: ClearVoice::Normal,
                ..Item::default()
            }],
            ..Timeline::default()
        };
        maker.production.change(|v| {
            if let Some(slot) = v.timeline.known_mut() {
                *slot = timeline.clone();
            }
        });

        // Run clear_voice_all directly: must terminate after 1 failed attempt instead of looping endlessly.
        maker.production.is_clearing_voice.store(true, Ordering::SeqCst);
        maker.clear_voice_all().await;

        assert!(!maker.production.is_clearing_voice.load(Ordering::SeqCst));
        assert!(maker.next_clear_voice().is_none(), "failed pair must not be retried automatically");
        let view = maker.voice_clear_view(&timeline);
        assert_eq!(view["running"], false);
        assert_eq!(view["failed"], json!(["bad:normal"]));

        // Changing something resets failed records so the pair becomes eligible to try once again.
        maker.reset_failed_clear_voice();
        assert_eq!(maker.next_clear_voice(), Some(("bad".into(), ClearVoice::Normal)));
    }
}
