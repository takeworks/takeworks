//! Videos made of the user's own files. Every change of the timeline goes through here, whoever asks for it.

use std::{fs, path::PathBuf, sync::PoisonError};

use serde::Deserialize;
use serde_json::Value;
use takeworks_library::{Footage, FootageKind};
use takeworks_media::{expected_bytes, free_clip_name};
use takeworks_sound::Catalogue;
use takeworks_timeline::{
    CaptionLook, Click, Command, Copy, FPS, History, Item, Kind, LONGEST_FILE, Media, Refused, Timeline, Track,
    WordFixes,
};
use takeworks_video::{StepName, Video};

use super::{Maker, place, reset, write_json};
use crate::{Desk, Error, Result, work::busy};

/// Where the steps to go back to are kept.
pub(super) const HISTORY: &str = "timeline-history.json";
/// What has to stay free on the disk.
const SPARE_BYTES: u64 = 1 << 30;
/// Sounds that ship with the app, and songs of the library, in [`Media::footage`].
pub(super) const SHIPPED: &str = "sound:";
pub(super) const SONG: &str = "music:";

/// What the interface asks for.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
enum Wish {
    /// Changes of what is there, made for the revision `base`.
    Edit {
        commands: Vec<Command>,
        base: Option<u64>,
    },
    /// Puts a file on it. `footage`: its id, `sound:` and a name, or `music:` and a code.
    Use {
        footage: String,
        #[serde(default)]
        track: Option<Track>,
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        start: u32,
        /// For a layer, see [`Command::Add`].
        #[serde(default)]
        row: Option<u32>,
        #[serde(default)]
        new_row: bool,
    },
    /// Tries again to copy a file.
    Retry {
        media: String,
    },
    /// Gets what a page an agent drew needs before its scenes can be cut. Changes nothing.
    Begin,
    /// Writes what is said over the picture. `again`: also where captions are already.
    MakeCaptions {
        #[serde(default)]
        look: Option<CaptionLook>,
        #[serde(default)]
        again: bool,
    },
    /// Listens to talking clips on the main track so they can be edited by their words.
    HearWords,
    StopCaptions,
    Undo,
    Redo,
}

/// A file somebody wants to use.
pub(super) struct Wanted {
    footage: String,
    name: String,
    kind: FootageKind,
    seconds: f64,
    has_sound: bool,
    size: Option<(u32, u32)>,
    clicks: Vec<Click>,
}

impl From<Footage> for Wanted {
    fn from(file: Footage) -> Self {
        Self {
            footage: file.id,
            name: file.name,
            kind: file.kind,
            seconds: file.seconds.unwrap_or_default(),
            has_sound: file.kind == FootageKind::Audio || file.sound.unwrap_or_default(),
            size: file.width.zip(file.height),
            clicks: Vec::new(),
        }
    }
}

impl Desk {
    /// The sounds that ship with the app, as the interface shows them.
    pub fn shipped_sounds(&self) -> Result<Value> {
        Ok(Catalogue::read(&self.places.kits.join("sounds"))?.view())
    }

    /// The file of one of them.
    pub fn shipped_sound(&self, name: &str) -> Option<PathBuf> {
        let sounds = self.places.kits.join("sounds");
        let catalogue = Catalogue::read(&sounds).ok()?;
        let name = &catalogue.get(name)?.name;
        Some(sounds.join("audio").join(format!("{name}.flac"))).filter(|file| file.is_file())
    }
}

impl Maker {
    /// Does what the editor asks for.
    pub(super) async fn edit_timeline(&self, input: &Value) -> Result<()> {
        if !self.can_cut() {
            return Err(Error::Refused("This video has no timeline to edit yet"));
        }
        let wish = Wish::deserialize(input).map_err(|_| Error::Refused("No such command"))?;
        if matches!(wish, Wish::Begin) {
            self.renew_old_small_pictures();
            return if self.has_timeline() { Ok(()) } else { self.prepare_page_sound().await };
        }
        if self.production.read(|video| video.review.is_some()) {
            // otherwise nobody could say what goes back with it
            return Err(Error::Refused("Keep or discard the edit first"));
        }
        if matches!(wish, Wish::StopCaptions) {
            self.production.stop_captions.notify_waiters();
            return Ok(());
        }
        self.begin_to_cut().await?;
        if let Wish::MakeCaptions { look, again } = wish {
            return self.start_captions(look, again);
        }
        if matches!(wish, Wish::HearWords) {
            return self.start_hearing();
        }
        let maker = self.clone();
        busy(move |_| match wish {
            Wish::Edit { commands, base } => {
                let frame = maker.video().frame();
                let commands: Vec<_> =
                    commands.into_iter().map(|command| command.in_frame(frame.width, frame.height)).collect();
                maker.change_items(|timeline| {
                    timeline.apply(&commands, base).map_err(|e| match e {
                        Refused::Outdated => {
                            Error::Refused("The timeline changed in the meantime. Look at it and try again")
                        }
                        e => e.into(),
                    })
                })
            }
            Wish::Use { footage, track, index, start, row, new_row } => {
                let wanted = maker.find(&footage)?;
                let media = maker.new_media(wanted)?;
                maker.change_items(|timeline| {
                    let id = timeline.add_media(media.clone());
                    try_again(timeline, &id);
                    Ok(timeline.apply(&[Command::Add { media: id, track, index, start, row, new_row }], None)?)
                })
            }
            Wish::Retry { media } => {
                maker.production.change(|video| video.timeline.known_mut().map(|timeline| try_again(timeline, &media)));
                Ok(())
            }
            Wish::Begin | Wish::MakeCaptions { .. } | Wish::HearWords | Wish::StopCaptions => Ok(()),
            Wish::Undo => maker.go_through_history(History::undo),
            Wish::Redo => maker.go_through_history(History::redo),
        })
        .await?;
        self.start_copies();
        self.reset_failed_clear_voice();
        self.start_clear_voice();
        self.draw_cover();
        Ok(())
    }

    /// Whether this video is edited on a timeline. One that is filled in from a form has a page instead.
    pub(super) fn has_timeline(&self) -> bool {
        self.production.read(is_arranged)
    }

    /// The clip of this file that was put on the timeline last.
    pub fn latest_use(&self, footage: &str) -> Option<String> {
        self.production.read(|video| {
            let timeline = video.timeline.known()?;
            let media = timeline.media.iter().find(|media| media.footage == footage)?;
            let number = |id: &str| id.trim_start_matches(|letter: char| !letter.is_ascii_digit()).parse::<u64>().ok();
            let uses = timeline.items.iter().filter(|item| item.media == media.id);
            uses.max_by_key(|item| number(&item.id)).map(|item| item.id.clone())
        })
    }

    /// How many changes can be taken back, and made again.
    pub(super) fn history_counts(&self) -> (usize, usize) {
        self.with_history(|history| history.counts())
    }

    fn history_file(&self) -> PathBuf {
        self.production.folder().join(HISTORY)
    }

    /// Changes wait for each other here.
    pub(super) fn with_history<T>(&self, work: impl FnOnce(&mut History) -> T) -> T {
        let mut history = self.production.history.lock().unwrap_or_else(PoisonError::into_inner);
        let read = || fs::read(self.history_file()).ok().and_then(|file| serde_json::from_slice(&file).ok());
        work(history.get_or_insert_with(|| read().unwrap_or_default()))
    }

    pub(super) fn save_history(&self, history: &History) -> Result<()> {
        write_json(&self.history_file(), history)
    }

    pub(super) fn change_items(&self, change: impl FnOnce(&mut Timeline) -> Result<()>) -> Result<()> {
        self.with_history(|history| {
            let before = self.change_timeline(change)?;
            if let Some((items, fixes)) = before {
                history.keep_all(items, fixes);
                write_json(&self.history_file(), history)?;
            }
            Ok(())
        })
    }

    /// Everything an agent changes in one turn is one step, as long as nobody else changes something in between.
    pub(super) fn change_as_agent(&self, change: impl FnOnce(&mut Timeline) -> Result<()>) -> Result<()> {
        self.with_history(|history| {
            let mut last = self.production.agent_step.lock().unwrap_or_else(PoisonError::into_inner);
            let revision = || self.production.read(|video| video.timeline.known().map(|timeline| timeline.revision));
            let goes_on = last.is_some() && *last == revision();
            let Some((items, fixes)) = self.change_timeline(change)? else { return Ok(()) };
            *last = revision();
            if !goes_on {
                history.keep_all(items, fixes);
                write_json(&self.history_file(), history)?;
            }
            Ok(())
        })
    }

    /// The revision the agent's change of the timeline in this turn left, if it made one.
    pub(super) fn agent_step(&self) -> Option<u64> {
        *self.production.agent_step.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes back what an agent changed on the timeline. False: something changed after it, so it stays.
    pub(super) fn take_back_agent_step(&self, step: Option<u64>) -> Result<bool> {
        let Some(step) = step else { return Ok(true) };
        if self.production.read(|video| video.timeline.known().map(|timeline| timeline.revision)) != Some(step) {
            return Ok(false);
        }
        self.go_through_history(History::undo)?;
        Ok(true)
    }

    fn go_through_history(&self, go: fn(&mut History, &mut Timeline) -> bool) -> Result<()> {
        self.with_history(|history| {
            let frame = self.video().frame();
            let changed = self.change_timeline(|timeline| {
                go(history, timeline);
                // the frame is not a step, so an older one may have been used then
                timeline.use_frame((frame.width, frame.height));
                Ok(())
            })?;
            if changed.is_some() { write_json(&self.history_file(), history) } else { Ok(()) }
        })
    }

    /// The answer: the items and word fixes from before, if either changed.
    fn change_timeline(
        &self,
        change: impl FnOnce(&mut Timeline) -> Result<()>,
    ) -> Result<Option<(Vec<Item>, WordFixes)>> {
        self.production.change(|video| {
            let Some(timeline) = video.timeline.known_mut() else {
                return Err(Error::Refused("This video was edited with a newer version of TakeWorks. Update the app"));
            };
            let old = timeline.clone();
            if let Err(e) = change(timeline) {
                *timeline = old;
                return Err(e);
            }
            let is_changed = timeline.items != old.items || timeline.fixes != old.fixes;
            let seconds = timeline.seconds();
            if is_arranged(video) {
                video.duration = seconds;
            }
            if is_changed {
                has_changed(video);
            }
            Ok(is_changed.then_some((old.items, old.fixes)))
        })
    }

    // ---- files

    /// Finds what can be put on the timeline.
    pub(super) fn find(&self, id: &str) -> Result<Wanted> {
        let sound = |name: String, seconds| Wanted {
            footage: id.to_owned(),
            name,
            kind: FootageKind::Audio,
            seconds,
            has_sound: true,
            size: None,
            clicks: Vec::new(),
        };
        let missing = Error::Refused("This file is no longer in Footage");
        if let Some(name) = id.strip_prefix(SHIPPED) {
            let catalogue = Catalogue::read(&self.desk.places.kits.join("sounds"))?;
            let found = catalogue.get(name).ok_or(missing)?;
            return Ok(sound(found.name.clone(), found.duration.as_f64().unwrap_or_default()));
        }
        if let Some(code) = id.strip_prefix(SONG) {
            let track = self.desk.library.track(code)?.ok_or(missing)?;
            return Ok(sound(track.name, track.duration));
        }
        let video = self.video();
        let files = self.desk.library.footage_for(place(&video))?;
        let file = files.into_iter().find(|file| file.id == id).ok_or(missing)?;
        let clicks = self.desk.library.footage_clicks(&file);
        let clicks = clicks.iter().map(|click| Click { at: picture_at(click.time), x: click.x, y: click.y }).collect();
        Ok(Wanted { clicks, ..file.into() })
    }

    /// Where the original of a file is.
    pub(super) fn original(&self, footage: &str) -> Result<PathBuf> {
        if let Some(name) = footage.strip_prefix(SHIPPED) {
            return Ok(self.desk.places.kits.join("sounds/audio").join(format!("{name}.flac")));
        }
        if let Some(code) = footage.strip_prefix(SONG) {
            return Ok(self.desk.library.track_file(code));
        }
        let all = self.desk.library.footage()?;
        let found = all.iter().find(|file| file.id == footage).map(|file| self.desk.library.footage_file(file));
        found.filter(|file| file.is_file()).ok_or(Error::Refused("The original file is not on this computer now"))
    }

    pub(super) fn new_media(&self, wanted: Wanted) -> Result<Media> {
        let known = self.production.read(|video| {
            let timeline = video.timeline.known()?;
            timeline.media.iter().find(|media| media.footage == wanted.footage).cloned()
        });
        if let Some(known) = known {
            return Ok(known);
        }
        if wanted.seconds > LONGEST_FILE {
            return Err(Error::Refused("A file can be at most 30 minutes long"));
        }
        self.original(&wanted.footage)?;
        let bytes = expected_bytes(wanted.kind, wanted.seconds, wanted.has_sound);
        let waiting: u64 = self.production.read(|video| {
            let media = video.timeline.known().map(|timeline| timeline.media.as_slice()).unwrap_or_default();
            media.iter().filter(|media| media.copy == Copy::Running).map(|media| media.bytes).sum()
        });
        let free = self.desk.host.free_bytes(&self.production.folder());
        if free.is_some_and(|free| free < bytes + waiting + SPARE_BYTES) {
            return Err(Error::NoSpace { needed: bytes + SPARE_BYTES, free: free.unwrap_or_default() });
        }
        let clip = self.production.read(|video| {
            let ours = video.timeline.known().map(|timeline| timeline.media.as_slice()).unwrap_or_default();
            free_clip_name(&wanted.name, |name| {
                ours.iter().any(|media| media.clip == name) || video.footage.iter().any(|clip| clip.clip == name)
            })
        });
        let (width, height) = wanted.size.unwrap_or_default();
        let kind = match wanted.kind {
            FootageKind::Video => Kind::Video,
            FootageKind::Image => Kind::Image,
            FootageKind::Audio => Kind::Audio,
        };
        Ok(Media {
            kind,
            clip,
            footage: wanted.footage,
            name: wanted.name,
            // the copy is counted when it is there
            frames: if kind == Kind::Image { 0 } else { pictures(wanted.seconds) },
            sound: wanted.has_sound,
            width,
            height,
            clicks: wanted.clicks,
            copy: Copy::Running,
            bytes,
            ..Media::default()
        })
    }
}

/// Whether this video is made on a timeline from the start. One that fills in a skill has a page instead.
pub(super) fn is_arranged(video: &Video) -> bool {
    video.by_hand && video.fill_in_skill.is_none()
}

/// A file that could not be copied is tried again.
pub(super) fn try_again(timeline: &mut Timeline, id: &str) {
    if let Some(media) = timeline.media.iter_mut().find(|media| media.id == id && media.copy == Copy::Failed) {
        (media.copy, media.progress) = (Copy::Running, 0.0);
        media.problem.clear();
    }
}

/// The finished file no longer shows what is on the timeline.
pub(super) fn has_changed(video: &mut Video) {
    if is_arranged(video) {
        video.version += 1;
    } else {
        // the page is the same, only the file shows something else
        video.mp4 = None;
    }
    if video.current.is_none() {
        reset(video, &[StepName::Export]);
    }
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a file is at most half an hour long")]
fn picture_at(seconds: f64) -> u32 {
    (seconds * f64::from(FPS)).floor() as u32
}

fn pictures(seconds: f64) -> u32 {
    picture_at(seconds).max(1)
}
