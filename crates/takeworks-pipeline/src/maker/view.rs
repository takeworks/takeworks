//! What the windows show of a video, and the files the user adds to one.

use std::{path::PathBuf, sync::atomic::Ordering};

use serde_json::{Map, Value, json};
use takeworks_library::Track;
use takeworks_media::add_photo;
use takeworks_sound::{convert, measure};
use takeworks_timeline::{Line, Timeline};
use takeworks_video::{Picture, StepName};

use super::Maker;
use crate::{Desk, Error, Result, production::now, work::busy};

fn merge(all: &mut Map<String, Value>, more: Value) {
    if let Value::Object(more) = more {
        all.extend(more);
    }
}

impl Maker {
    /// The video as the studio shows it. What only the pipeline needs stays out.
    pub fn view(&self) -> Value {
        let video = self.video();
        let mut view = Map::new();
        merge(&mut view, video.to_json().unwrap_or_default());
        for hidden in ["session_id", "read", "documents"] {
            view.remove(hidden);
        }
        merge(
            &mut view,
            json!({
                "version": video.version,
                "v": video.revision,
                "documents": video.documents.iter().map(|document| &document.name).collect::<Vec<_>>(),
                "running": self.production.is_running(),
                "citing": self.production.is_citing.load(Ordering::Relaxed),
                "can_learn": self.can_learn(),
                "aspect": video.frame().code,
                "now": now(),
                "undo": self.version_count(),
            }),
        );
        if let Some(timeline) = self.drawn_timeline() {
            view.insert("arranged".into(), json!(!timeline.is_as_drawn()));
            view.insert("timeline".into(), json!(timeline));
        }
        let timeline = self.drawn_timeline().or_else(|| video.timeline.known().cloned());
        if let Some(timeline) = timeline.filter(|_| self.can_cut()) {
            view.insert("captions".into(), json!(captions(&timeline)));
            view.insert("paths".into(), paths(&timeline));
            view.insert("crossings".into(), crossings(&timeline));
            view.insert("captioning".into(), self.captions_view(&timeline));
            view.insert("voice_clear".into(), self.voice_clear_view(&timeline));
            view.insert("words".into(), self.words_view(&timeline));
        }
        if let Some(before) = video.review.as_ref().and_then(|review| review.arranged.as_ref())
            && let Some(arranged) = view.get_mut("review").and_then(|review| review.get_mut("arranged"))
        {
            arranged["captions"] = json!(captions(&before.timeline));
            arranged["paths"] = paths(&before.timeline);
            arranged["crossings"] = crossings(&before.timeline);
        }
        if let Some(why) = self.why_no_timeline() {
            view.insert("no_timeline".into(), json!(why));
        }
        if self.can_cut() {
            view.insert("timeline_undo".into(), json!(self.history_counts()));
        }
        Value::Object(view)
    }

    /// The few things the list of videos shows.
    pub fn summary(&self) -> Value {
        let is_running = self.production.is_running();
        // it is drawn once the first clip is copied
        let has_cover = self.production.folder().join("shots").join(super::hand_export::COVER).is_file();
        self.production.read(|video| {
            let started = match video.current {
                Some(step) => video.steps.started(step),
                None => video.editing.as_ref().map(|work| work.started),
            };
            json!({
                "id": video.id, "name": video.name, "waiting": video.waiting,
                // cut by hand, what an agent drew has another length than its page
                "duration": video.timeline.known().map_or(video.duration, takeworks_timeline::Timeline::seconds),
                "error": video.error, "needs_user": video.needs_user, "current": video.current, "created": video.created, "project": video.project,
                "running": is_running, "started": started,
                "picture": match video.timeline.known() {
                    Some(timeline) if video.by_hand => {
                        (has_cover && timeline.has_picture()).then_some(super::hand_export::COVER)
                    }
                    None if has_cover && video.fill_in_skill.is_some() => Some(super::hand_export::COVER),
                    _ => video.scenes.first().filter(|scene| !scene.picture.is_empty()).map(|scene| scene.picture.as_str()),
                },
                "version": video.version, "mp4": video.mp4.as_ref().map(|file| file.version),
                // nobody checks what is made without an agent, it only has to be there
                "done": match video.timeline.known() {
                    Some(timeline) => timeline.has_picture(),
                    None => video.steps.is_done(StepName::Check) || (video.by_hand && video.version > 0),
                },
                "by_hand": video.by_hand, "fill_in_skill": video.fill_in_skill, "aspect": video.frame().code,
            })
        })
    }

    /// Adds a picture of the user to the page's folder.
    pub async fn add_picture(&self, bytes: Vec<u8>, name: &str) -> Result<Picture> {
        // two at once would get the same file name
        let _turn = self.production.adding_picture.lock().await;
        let (web, name) = (self.production.web(), name.to_owned());
        let already = self.production.read(|video| video.pictures.len());
        let photo = busy(move |stop| Ok(add_photo(bytes, &name, already, &web, stop)?)).await?;
        let picture = Picture {
            file: photo.file,
            w: photo.width.into(),
            h: photo.height.into(),
            name: photo.name,
            ..Picture::default()
        };
        self.production.change(|video| video.pictures.push(picture.clone()));
        Ok(picture)
    }
}

impl Desk {
    /// Adds a song to the library, with its beat.
    pub async fn add_song(&self, file: PathBuf, name: String) -> Result<Track> {
        let library = self.library.clone();
        busy(move |stop| {
            let beat = measure(&file, stop).map_err(unreadable)?;
            let folder = tempfile::tempdir()?;
            let song = folder.path().join("song.m4a");
            convert(&file, &song, stop).map_err(unreadable)?;
            let track = Track {
                code: String::new(),
                name,
                credit: takeworks_library::probe(&file).credit,
                duration: beat.duration,
                beat: beat.beat,
                first_beat: beat.first_beat,
                bpm: beat.bpm,
                drop_at: beat.drop_at,
                drop_points: beat.drop_points,
                clear: beat.clear,
                last_used: None,
            };
            Ok(library.add_track(&song, track)?)
        })
        .await
    }
}

fn unreadable(e: takeworks_sound::Error) -> Error {
    if e.is_for_user() { e.into() } else { Error::Refused("Could not read this track") }
}

/// How the items that move do it, by their id.
fn paths(timeline: &Timeline) -> Value {
    timeline
        .items
        .iter()
        .filter(|item| !item.keys.is_empty())
        .map(|item| (item.id.clone(), json!(item.paths())))
        .collect()
}

/// Where an item goes over into the next one, and where the picture of both is then, one for each picture. `held`: how
/// long each one stands still because its file has no more.
fn crossings(timeline: &Timeline) -> Value {
    let crossings = timeline.crossings();
    let all = crossings.iter().map(|crossing| {
        let ways = crossing.poses().map(|poses| {
            poses.iter().map(|pose| json!({"x": pose.x, "scale": pose.scale, "opacity": pose.opacity})).collect::<Vec<_>>()
        });
        json!({"id": crossing.second.item.id, "after": crossing.first.item.id, "start": crossing.start(), "end": crossing.end(), "held": crossing.held(), "ways": ways})
    });
    all.collect()
}

/// The captions where they are seen. `shown`: what is seen one after the other, as first picture, the one after the last,
/// the words, and the word with another colour.
fn captions(timeline: &Timeline) -> Vec<Value> {
    let line = |line: &Line| {
        let shown = line.writings().into_iter().map(|writing| {
            json!([writing.start, writing.end, writing.text.words, writing.light.map(|(word, _)| word)])
        });
        json!({"id": line.item.id, "start": line.start, "end": line.end, "from": line.from, "speed": line.speed, "first": line.first_word(), "text": line.text(),
            "shown": shown.collect::<Vec<_>>()})
    };
    timeline.captions().iter().map(line).collect()
}
