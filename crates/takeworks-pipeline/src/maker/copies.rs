//! Copies the files of a timeline into the video, one after another, while the user goes on.

use std::{
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

use serde_json::{Value, json};
use takeworks_library::FootageKind;
use takeworks_media::{Copied, Whole, copy_light, light_file, mark_copies};
use takeworks_timeline::{Copy, Kind, Media};

use super::{
    Maker,
    timeline::{has_changed, is_arranged},
};
use crate::{Desk, Result, work::busy};

/// How much more has to be done before it is told again.
const STEP: f64 = 0.02;
/// Where it is kept that light copies are being made. The lanes come before it.
const LIGHT: usize = 2;

/// Sounds and photos take a moment, so they do not wait for the videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lane {
    Quick,
    Videos,
}

impl Lane {
    fn of(kind: Kind) -> Self {
        if kind == Kind::Video { Self::Videos } else { Self::Quick }
    }
}

impl Desk {
    /// Goes on with copies that were not finished when the app closed.
    pub fn resume_copies(self: &std::sync::Arc<Self>) {
        for production in self.productions.list().into_iter().filter(|production| production.held().is_none()) {
            let maker = self.maker(production);
            maker.start_copies();
            maker.start_clear_voice();
        }
        tokio::spawn(self.clone().mark_older_copies());
    }

    /// Copies of earlier versions look lighter in the window than in the export. This is done once for each of them.
    async fn mark_older_copies(self: std::sync::Arc<Self>) {
        for production in self.productions.list().into_iter().filter(|production| production.held().is_none()) {
            let folder = production.folder();
            if let Err(e) = busy(move |stop| Ok(mark_copies(&folder, stop)?)).await {
                takeworks_video::diagnostic!("the copies of a video could not be marked: {e:?}");
            }
        }
    }
}

impl Maker {
    /// Copies what is still missing, unless that is going on already.
    pub(super) fn start_copies(&self) {
        for lane in [Lane::Quick, Lane::Videos] {
            if self.next_copy(lane).is_none() || self.is_copying(lane).swap(true, Ordering::SeqCst) {
                continue;
            }
            let maker = self.clone();
            tokio::spawn(async move {
                tokio::select! {
                    () = maker.production.stop_copies.notified() => {}
                    () = maker.copy_all(lane) => {}
                }
            });
        }
    }

    /// The clips that have a light copy for the preview, and how many still wait for one. Asking starts the work.
    pub fn light_copies(&self) -> Value {
        let folder = self.production.folder();
        let (ready, missing): (Vec<_>, Vec<_>) =
            self.finished_clips().into_iter().partition(|clip| light_file(&folder, clip).is_file());
        let is_free = |maker: &Self| !maker.production.is_copying[LIGHT].swap(true, Ordering::SeqCst);
        if !missing.is_empty() && is_free(self) {
            let (maker, clips) = (self.clone(), missing.clone());
            tokio::spawn(async move {
                tokio::select! {
                    () = maker.production.stop_copies.notified() => {}
                    () = maker.copy_lightly(clips) => {}
                }
                maker.production.is_copying[LIGHT].store(false, Ordering::SeqCst);
            });
        }
        json!({"ready": ready, "left": missing.len()})
    }

    async fn copy_lightly(&self, clips: Vec<String>) {
        for clip in clips {
            let folder = self.production.folder();
            let name = clip.clone();
            if let Err(e) = busy(move |stop| Ok(copy_light(&folder, &name, stop)?)).await {
                takeworks_video::diagnostic!("{clip} has no light copy: {e:?}");
            }
        }
    }

    fn finished_clips(&self) -> Vec<String> {
        self.production.read(|video| {
            let media = video.timeline.known().map(|timeline| timeline.media.as_slice()).unwrap_or_default();
            let films = media.iter().filter(|media| media.kind == Kind::Video && media.copy == Copy::Ready);
            films.map(|media| media.clip.clone()).collect()
        })
    }

    fn is_copying(&self, lane: Lane) -> &AtomicBool {
        &self.production.is_copying[lane as usize]
    }

    async fn copy_all(&self, lane: Lane) {
        loop {
            while let Some(media) = self.next_copy(lane) {
                let copied = self.copy(&media).await;
                self.change_media(&media.id, |media| match &copied {
                    Ok(copied) => {
                        (media.copy, media.progress, media.bytes) = (Copy::Ready, 1.0, copied.bytes);
                        if let Some((width, height)) = copied.size {
                            (media.width, media.height) = (width, height);
                        }
                        media.clear = copied.is_clear;
                    }
                    Err(e) => {
                        takeworks_video::diagnostic!("{} could not be copied: {e:?}", media.clip);
                        media.copy = Copy::Failed;
                        media.problem = if e.is_for_user() { e.to_string() } else { "It could not be read".into() };
                    }
                });
                if let Ok(copied) = copied {
                    self.measured(&media, copied);
                    self.start_clear_voice();
                    self.draw_cover();
                }
            }
            self.is_copying(lane).store(false, Ordering::SeqCst);
            // one may have come in just before that
            if self.next_copy(lane).is_none() || self.is_copying(lane).swap(true, Ordering::SeqCst) {
                return;
            }
        }
    }

    /// The shortest one.
    fn next_copy(&self, lane: Lane) -> Option<Media> {
        self.production.read(|video| {
            let missing = video.timeline.known()?.media.iter().filter(|media| media.copy == Copy::Running);
            missing.filter(|media| Lane::of(media.kind) == lane).min_by_key(|media| media.frames).cloned()
        })
    }

    fn change_media(&self, id: &str, change: impl FnOnce(&mut Media)) {
        self.production.change(|video| {
            let timeline = video.timeline.known_mut();
            if let Some(media) = timeline.and_then(|timeline| timeline.media.iter_mut().find(|media| media.id == id)) {
                change(media);
            }
        });
    }

    /// Now it is known how many pictures there really are.
    fn measured(&self, media: &Media, copied: Copied) {
        if media.kind == Kind::Image {
            return;
        }
        self.production.change(|video| {
            let Some(timeline) = video.timeline.known_mut() else { return };
            let before = timeline.revision;
            timeline.measured(&media.id, copied.frames);
            let is_changed = timeline.revision != before;
            let seconds = timeline.seconds();
            if is_arranged(video) {
                video.duration = seconds;
            }
            if is_changed {
                has_changed(video);
            }
        });
    }

    async fn copy(&self, media: &Media) -> Result<Copied> {
        let (maker, media, folder) = (self.clone(), media.clone(), self.production.folder());
        busy(move |stop| {
            let source: PathBuf = maker.original(&media.footage)?;
            let whole = Whole {
                source: &source,
                kind: match media.kind {
                    Kind::Video => FootageKind::Video,
                    Kind::Image => FootageKind::Image,
                    Kind::Audio | Kind::Scene | Kind::Text | Kind::Shape => FootageKind::Audio,
                },
                seconds: f64::from(media.frames) / f64::from(takeworks_timeline::FPS),
                video: &folder,
                clip: &media.clip,
            };
            if media.sound {
                whole.copy_sound(stop)?;
                // from now on it can be heard
                maker.change_media(&media.id, |media| media.progress = 0.01);
            }
            if media.kind != Kind::Audio {
                let (watcher, id, mut told) = (maker.clone(), media.id.clone(), 0.01);
                whole.copy_picture(stop, move |done| {
                    if done >= told + STEP {
                        told = done;
                        watcher.change_media(&id, |media| media.progress = done);
                    }
                })?;
            }
            Ok(whole.finish(stop)?)
        })
        .await
    }
}
