//! Scenes an agent drew on the timeline of the user. The page stays as it is: the timeline says which of its
//! pictures are shown when, and its sound is cut along with them.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::PoisonError,
};

use serde_json::json;
use sha2::{Digest, Sha256};
use takeworks_library::FootageKind;
use takeworks_media::Whole;
use takeworks_programs::{Run, arguments};
use takeworks_sound::{Loudness, PageParts, split_page, stepping_back};
use takeworks_timeline::{FPS, Media, Page, PageLevels, PageScene, Placed, Timeline};
use takeworks_video::{StepName, StoredTimeline, Video};

use super::{Maker, check::Shots, timeline::is_arranged, voice::read_json};
use crate::{Error, Result, work::busy};

/// Sound of the page without its music: all of it, the voice and the effects. Each is a clip in `build`.
const SOUND: &str = "page-sound";
const VOICE: &str = "page-voice";
const EFFECTS: &str = "page-effects";
/// Says whether voice, effects and music were found, in `build`. It is written after them.
const NOTE: &str = "page-parts.json";
pub(super) const FILM: &str = "page.mp4";
/// How loud the voice is, in `build`.
const LOUDNESS: &str = "page-loudness.json";
/// Name of the copy of the music.
const MUSIC: &str = "page-music";
/// Samples of one channel in a hundredth of a second.
const STEP: u64 = 480;

/// Whether the scenes of this video can be cut.
pub(super) fn has_scenes(video: &Video) -> bool {
    !video.by_hand && video.version > 0 && video.duration > 0.0 && !video.scenes.is_empty()
}

/// What the page has now, counted in pictures.
fn page_of(video: &Video, folder: &Path) -> Page {
    let end = pictures(video.duration).max(1);
    let firsts: Vec<u32> = video.scenes.iter().map(|scene| first_picture(scene.a).min(end - 1)).collect();
    let scenes = video.scenes.iter().enumerate().map(|(i, scene)| {
        // the first one starts with the video, whatever its label says
        let first = if i == 0 { 0 } else { firsts[i] };
        let next = firsts.get(i + 1).copied().unwrap_or(end);
        PageScene { name: scene.name.clone(), first, frames: next.saturating_sub(first).max(1) }
    });
    Page { scenes: scenes.collect(), music: has_parts(folder).then_some(end) }
}

/// Whether voice, music and effects are there, each for itself.
fn has_parts(folder: &Path) -> bool {
    let build = folder.join("build");
    let part = |name: &str| build.join(format!("{name}.wav"));
    // of an old video that has only some of them it is known after somebody listened
    may_have_parts(folder)
        && (["fx", "pre"].iter().all(|name| part(name).is_file())
            || is_newer(&build.join(NOTE), &part("mix"))
                && fs::read(build.join(NOTE)).is_ok_and(|note| note.as_slice() == b"true"))
}

/// Whether it is worth listening for them. A cut from another video has one sound, whatever an older version left
/// there.
fn may_have_parts(folder: &Path) -> bool {
    let part = |name: &str| folder.join("build").join(format!("{name}.wav"));
    !folder.join("plan.json").exists() && ["voice", "bed", "mix"].iter().all(|name| part(name).is_file())
}

fn is_newer(file: &Path, than: &Path) -> bool {
    let made = |file: &Path| fs::metadata(file).and_then(|about| about.modified()).ok();
    made(file).zip(made(than)).is_some_and(|(file, than)| file >= than)
}

/// The sound of the page now, or before a change that waits for the user's yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Side {
    Now,
    Before,
}

impl Side {
    fn clip(self, name: &str) -> String {
        if self == Self::Now { name.to_owned() } else { format!("{name}-before") }
    }

    fn file(self, folder: &Path, name: &str) -> PathBuf {
        folder.join("build").join(format!("clip-{}.wav", self.clip(name)))
    }

    /// The files of the page that are heard, and how loud each is.
    pub(super) fn heard(self, folder: &Path, levels: PageLevels) -> Vec<(PathBuf, f64)> {
        let all = self.file(folder, SOUND);
        let (voice, effects) = (self.file(folder, VOICE), self.file(folder, EFFECTS));
        let (loud, louder) = (levels.voice.loudness(), levels.effects.loudness());
        #[expect(clippy::float_cmp, reason = "both were set, not computed")]
        if !voice.is_file() || !effects.is_file() {
            vec![(all, levels.whole.loudness())]
        } else if loud == louder {
            vec![(all, loud)]
        } else {
            vec![(voice, loud), (effects, louder)]
        }
    }
}

/// Everything that is heard with the page. An old video may only have the file the app plays.
fn whole_sound(folder: &Path) -> Option<PathBuf> {
    [folder.join("build/mix.wav"), folder.join("listen.m4a")].into_iter().find(|file| file.is_file())
}

impl Maker {
    /// The timeline of a video an agent drew, also before anything on it was changed.
    pub(super) fn drawn_timeline(&self) -> Option<Timeline> {
        let folder = self.production.folder();
        self.production.read(|video| match &video.timeline {
            _ if !has_scenes(video) => None,
            StoredTimeline::Known(timeline) => Some(timeline.clone()),
            StoredTimeline::Unknown(newer) if !newer.is_null() => None,
            StoredTimeline::Unknown(_) => Some(Timeline::of_page(&page_of(video, &folder))),
        })
    }

    /// Why a video with a picture cannot be shown on the timeline. None for one that can, or that has no picture yet.
    pub(super) fn why_no_timeline(&self) -> Option<&'static str> {
        let folder = self.production.folder();
        self.production.read(|video| match &video.timeline {
            _ if video.by_hand || video.version == 0 => None,
            StoredTimeline::Unknown(newer) if !newer.is_null() => {
                Some("This video was edited with a newer version of TakeWorks. Update the app to cut it here.")
            }
            _ if !has_scenes(video) => Some("This video has no scenes, so there is nothing to put on the timeline."),
            _ if whole_sound(&folder).is_none() => Some("The sound of this video is gone, so it cannot be cut."),
            _ => None,
        })
    }

    /// Why there is no timeline to read or photograph yet, in words that name the next step.
    pub fn no_timeline_reason(&self) -> &'static str {
        if let Some(reason) = self.why_no_timeline() {
            return reason;
        }
        let folder = self.production.folder();
        self.production.read(|video| {
            if video.by_hand {
                "This video has nothing on its timeline yet. Add a clip or a photo first."
            } else if video.version == 0 || !video.steps.is_done(StepName::Visuals) {
                "The visuals are not drawn yet. Wait for build_visuals to finish, then read the timeline again."
            } else if !has_scenes(video) {
                "No timeline yet: run check_video first so the scenes of the page are read, then read the timeline again."
            } else if whole_sound(&folder).is_none() {
                "The sound of this video is gone, so it cannot be cut."
            } else {
                "No timeline yet."
            }
        })
    }

    /// Keeps the scenes of the page as the photos taken while drawing found them, so the timeline is there before
    /// the check step runs.
    pub(super) fn note_scenes(&self) {
        let folder = self.production.folder().join("shots");
        let Ok(shots) = read_json::<Shots>(&folder.join("check.json")) else { return };
        if shots.scenes.is_empty() {
            return;
        }
        let scenes = shots.pictured();
        self.production.change(|video| {
            if video.scenes.is_empty() && !video.by_hand {
                video.scenes = scenes;
            }
        });
    }

    /// From now on the video has a timeline of its own.
    pub(super) async fn begin_to_cut(&self) -> Result<()> {
        if self.production.read(|video| !has_scenes(video)) {
            return Ok(());
        }
        self.prepare_page_sound().await?;
        let folder = self.production.folder();
        self.production.change(|video| {
            if matches!(&video.timeline, StoredTimeline::Unknown(nothing) if nothing.is_null()) {
                video.timeline = StoredTimeline::Known(Timeline::of_page(&page_of(video, &folder)));
            }
        });
        Ok(())
    }

    /// The page may have other scenes now. What the user cut stays cut.
    pub(super) async fn follow_page(&self) -> Result<()> {
        if self.production.read(|video| !has_scenes(video) || video.timeline.known().is_none()) {
            return Ok(());
        }
        self.prepare_page_sound().await?;
        self.follow_page_now()
    }

    fn follow_page_now(&self) -> Result<()> {
        let folder = self.production.folder();
        self.change_history(|history| {
            self.production.change(|video| {
                let page = page_of(video, &folder);
                if let Some(timeline) = video.timeline.known_mut() {
                    let before = timeline.revision;
                    timeline.follow_page(&page, history);
                    // that is no change of its own: the agent's step is still the last one
                    let mut last = self.production.agent_step.lock().unwrap_or_else(PoisonError::into_inner);
                    *last = last.map(|step| if step == before { timeline.revision } else { step });
                }
            });
        })?;
        self.follow_script()
    }

    /// Takes the sound of the page apart, unless that was done since it was mixed.
    pub(super) async fn prepare_page_sound(&self) -> Result<()> {
        let folder = self.production.folder();
        // a timeline from when the page had one sound. Its music gets an item as soon as it is not in there any more
        let (is_cut_as_one, waits) = self.production.read(|video| {
            let timeline = video.timeline.known().filter(|_| has_scenes(video));
            let is_one = timeline.is_some_and(|timeline| !timeline.media.iter().any(Media::is_page_music));
            (is_one, video.review.is_some())
        });
        if is_cut_as_one && waits && Side::Now.file(&folder, SOUND).is_file() {
            return Ok(());
        }
        self.take_page_sound_apart().await?;
        if is_cut_as_one && has_parts(&folder) { self.follow_page_now() } else { Ok(()) }
    }

    async fn take_page_sound_apart(&self) -> Result<()> {
        // the second one finds it done
        let _turn = self.production.taking_apart.lock().await;
        let folder = self.production.folder();
        busy(move |stop| {
            let build = folder.join("build");
            let whole =
                whole_sound(&folder).ok_or(Error::Refused("The sound of this video is gone, so it cannot be cut"))?;
            let (sound, note) = (Side::Now.file(&folder, SOUND), build.join(NOTE));
            if is_newer(&sound, &whole) && is_newer(&note, &whole) {
                return Ok(());
            }
            fs::create_dir_all(&build)?;
            let (draft, music) = (build.join("clip-page-sound.part.wav"), Side::Now.file(&folder, MUSIC));
            let (voice, effects) = (Side::Now.file(&folder, VOICE), Side::Now.file(&folder, EFFECTS));
            // how loud it is, for the timeline
            let draw = |source: &Path, clip: &str| {
                Whole { source, kind: FootageKind::Audio, seconds: 0.0, video: &folder, clip }.finish(stop)
            };
            let to = PageParts {
                sound: &draft,
                voice: &voice,
                effects: &effects,
                music: &music,
                loudness: &build.join(LOUDNESS),
            };
            let is_split = may_have_parts(&folder) && split_page(&build, to, stop)?;
            if is_split {
                for (file, clip) in [(&music, MUSIC), (&voice, VOICE), (&effects, EFFECTS)] {
                    draw(file, clip)?;
                }
            } else {
                for clip in [VOICE, EFFECTS] {
                    let _ = fs::remove_file(Side::Now.file(&folder, clip));
                    let _ = fs::remove_file(folder.join("web/clips").join(format!("{clip}.json")));
                }
                let words = arguments!["-i", whole, "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le", &draft];
                Run::ffmpeg(words).wait(stop)?;
            }
            fs::rename(draft, &sound)?;
            draw(&sound, SOUND)?;
            Ok(fs::write(note, is_split.to_string())?)
        })
        .await
    }

    /// Keeps the sound of the page before its effects are mixed again. The file is only named twice: a new mix
    /// is another file.
    pub(super) async fn keep_page_sound(&self) -> Result<()> {
        if self.production.read(|video| video.timeline.known().is_none()) {
            return Ok(());
        }
        self.prepare_page_sound().await?;
        self.forget_page_sound();
        let folder = self.production.folder();
        busy(move |_| {
            for clip in [SOUND, VOICE, EFFECTS] {
                let [(now, peaks), (kept, kept_peaks)] = [Side::Now, Side::Before].map(|side| {
                    let peaks = folder.join("web/clips").join(format!("{}.json", side.clip(clip)));
                    (side.file(&folder, clip), peaks)
                });
                let _ = fs::remove_file(&kept_peaks);
                if !now.is_file() {
                    continue;
                }
                if fs::hard_link(&now, &kept).is_err() {
                    fs::copy(&now, &kept)?;
                }
                if peaks.is_file() {
                    fs::copy(peaks, kept_peaks)?;
                }
            }
            Ok(())
        })
        .await
    }

    /// The change was kept or discarded. A sound can be a large file.
    pub(super) fn forget_page_sound(&self) {
        for clip in [SOUND, VOICE, EFFECTS] {
            let _ = fs::remove_file(Side::Before.file(&self.production.folder(), clip));
        }
    }

    /// The picture of the whole page as a film, recorded only when the page is another one than last time.
    pub(super) async fn prepare_page_film(&self) -> Result<()> {
        let build = self.production.folder().join("build");
        let page = fs::read(self.production.web().join("index.html"))?;
        let about = self.production.read(|video| {
            json!([video.version, video.duration, video.frame().code, video.has_safe_zone(), video.footage.len()])
        });
        let key = format!("{:x}", Sha256::new().chain_update(page).chain_update(about.to_string()).finalize());
        let (film, note) = (build.join(FILM), build.join("page-film.txt"));
        if film.is_file() && fs::read_to_string(&note).is_ok_and(|old| old == key) {
            return Ok(());
        }
        let _ = fs::remove_file(&note);
        self.record_page(film).await?;
        Ok(fs::write(note, key)?)
    }
}

/// How loud the music of the page may be in the new order: it steps back while somebody speaks.
pub(super) fn lowered(placed: &[Placed], folder: &Path, end: u64, samples: impl Fn(u32) -> u64) -> Vec<f32> {
    let voice = Loudness::read(&folder.join("build").join(LOUDNESS));
    let mut levels = vec![0.0; usize::try_from(end / STEP).unwrap_or(0) + 1];
    for part in placed.iter().filter(|part| part.media.is_scene() && part.is_heard()) {
        let (start, from) = (samples(part.start), samples(part.media.first + part.item.from));
        for at in (0..samples(part.moving())).step_by(STEP as usize) {
            if let Some(level) = usize::try_from((start + at) / STEP).ok().and_then(|step| levels.get_mut(step)) {
                *level = voice.at(from + at) * part.item.volume * part.item.sounds.voice.loudness();
            }
        }
    }
    stepping_back(levels.into_iter())
}

/// How loud what steps back may be: quieter while anything else is heard that is not music of the page.
pub(super) fn under_speech(placed: &[Placed], folder: &Path, end: u64, samples: impl Fn(u32) -> u64) -> Vec<f32> {
    let page = Loudness::read(&folder.join("build").join(LOUDNESS));
    let mut levels = vec![0.0_f64; usize::try_from(end / STEP).unwrap_or(0) + 1];
    let speaks = |part: &&Placed| part.is_heard() && !part.item.steps_back && !part.media.is_page_music();
    for part in placed.iter().filter(speaks) {
        let outline = (!part.media.is_scene()).then(|| Outline::read(folder, &part.media.clip));
        let lift = outline.as_ref().map_or(1.0, Outline::lift);
        let (start, from) = (samples(part.start), samples(part.media.first + part.item.from));
        for at in (0..samples(part.moving())).step_by(STEP as usize) {
            let Some(level) = usize::try_from((start + at) / STEP).ok().and_then(|step| levels.get_mut(step)) else {
                break;
            };
            let own = outline.as_ref().map_or_else(
                || page.at(from + at) * part.item.sounds.voice.loudness(),
                |outline| outline.at((from + at) * u64::from(part.item.speed.percent()) / 100),
            );
            let picture = u32::try_from(at / samples(1)).unwrap_or(u32::MAX);
            *level = level.max(own * lift * part.item.loudness(part.media, picture));
        }
    }
    stepping_back(levels.into_iter())
}

/// The loud moments of a voice that is easy to hear, from 0 to 100.
const USUAL_VOICE: f64 = 30.0;

/// The outline of a sound, as the timeline shows it.
#[derive(serde::Deserialize)]
struct Outline {
    /// Values in a second.
    rate: u64,
    /// The loudest moment of each, from 0 to 100.
    peaks: Vec<u8>,
}

impl Outline {
    /// Without a file it counts as silent.
    fn read(folder: &Path, clip: &str) -> Self {
        let file = fs::read(folder.join("web/clips").join(format!("{clip}.json"))).unwrap_or_default();
        serde_json::from_slice(&file).unwrap_or(Self { rate: 0, peaks: Vec::new() })
    }

    /// How much louder a voice that was recorded quietly counts. Noise alone stays below what music steps back for.
    fn lift(&self) -> f64 {
        let mut all = self.peaks.clone();
        all.sort_unstable();
        let loud = all.get(all.len() * 19 / 20).copied().unwrap_or_default();
        (USUAL_VOICE / f64::from(loud.max(1))).clamp(1.0, 4.0)
    }

    /// About how loud it is at a sample. Speech is half as loud on average as its loudest moment.
    fn at(&self, sample: u64) -> f64 {
        let place = usize::try_from(sample * self.rate / 48_000).unwrap_or(usize::MAX);
        self.peaks.get(place).map_or(0.0, |peak| f64::from(*peak) / 200.0)
    }
}

/// The first picture that shows something from this second on. One earlier would still be the scene before.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a video is a few hours long at most")]
fn first_picture(second: f64) -> u32 {
    (second.max(0.0) * f64::from(FPS) - 0.001).ceil() as u32
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a video is a few hours long at most")]
fn pictures(seconds: f64) -> u32 {
    (seconds.max(0.0) * f64::from(FPS)).round() as u32
}

impl Maker {
    /// What can be made louder on its own in the scenes of the page, for the agent.
    pub(super) fn page_sounds(&self) -> &'static [&'static str] {
        let folder = self.production.folder();
        if self.production.read(|video| !has_scenes(video)) {
            &[]
        } else if has_parts(&folder) {
            &["voice", "effects"]
        } else {
            &["whole"]
        }
    }

    /// Whether the user, or an agent for them, can change a timeline here.
    pub(super) fn can_cut(&self) -> bool {
        self.production.read(|video| is_arranged(video) || has_scenes(video))
    }

    fn change_history(&self, change: impl FnOnce(&mut takeworks_timeline::History)) -> Result<()> {
        self.with_history(|history| {
            change(history);
            self.save_history(history)
        })
    }
}
