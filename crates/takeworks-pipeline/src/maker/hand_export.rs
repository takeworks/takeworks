//! What a timeline sounds like and looks like as a file.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, PoisonError},
};

use takeworks_media::{Backdrop, BlurBox, Change, Dress, Film, Pose, Shot, Size};
use takeworks_programs::Stop;
use takeworks_sound::{Arrangement, Part};
use takeworks_timeline::{Behind, ClearVoice, Copy, Crossing, FPS, Fit, Item, Kind, Placed, Timeline, Track, Way};
use takeworks_video::{ExportedFile, Video};

use super::{
    Maker,
    check::remove_folder,
    clear_voice,
    export::{WORK, new_work},
    redact,
    scenes::{FILM, Side, has_scenes, lowered, under_speech},
    sped::{AllSped, make_sped},
    spill::{ranges, shift},
    timeline::{has_changed, is_arranged},
    verify::{finalize_export_verification, snapshot_previous_export},
};
use crate::{Error, Result, work::busy};

/// The first pictures of a video may still be coming in. The list shows it as it is this many pictures later.
const SETTLED: usize = 15;
/// Samples of one channel for each picture.
const SAMPLES: u32 = 48_000 / FPS;
/// The picture the list of videos shows.
pub(super) const COVER: &str = "cover.jpg";

/// The poses of the timeline for the one who draws them.
pub(super) fn poses(poses: Vec<takeworks_timeline::Pose>) -> Vec<Pose> {
    let pose = |pose: takeworks_timeline::Pose| {
        let takeworks_timeline::Pose { x, y, scale, rotation, opacity } = pose;
        Pose { x, y, scale, rotation, opacity }
    };
    poses.into_iter().map(pose).collect()
}

/// How something looks once it has come in, for a single picture.
fn settled(poses: &[Pose]) -> Vec<Pose> {
    poses.get(SETTLED.min(poses.len().saturating_sub(1))).copied().into_iter().collect()
}

/// What is done to the picture of an item.
pub(super) fn dress(placed: &Placed) -> Dress {
    let (item, media) = (placed.item, placed.media);
    Dress {
        size: Size { width: media.width, height: media.height },
        crop: [item.crop.left, item.crop.top, item.crop.right, item.crop.bottom],
        mirror: (item.mirror_x, item.mirror_y),
        round: item.round,
        behind: match item.behind {
            Behind::Color(color) => Backdrop::Color(color.0),
            Behind::Blur => Backdrop::Blur,
        },
        covers: item.follows.is_some(),
        colours: (!item.tone.is_none()).then(|| item.tone.matrix()),
    }
}

pub(super) fn shot(folder: &Path, placed: &Placed) -> Shot {
    shot_with_blurs(folder, placed, Vec::new())
}

/// The shot of one item, with the face blur boxes that were found for it.
fn shot_with_blurs(folder: &Path, placed: &Placed, blurs: Vec<BlurBox>) -> Shot {
    let mut poses = poses(placed.poses());
    let mut dress = dress(placed);
    if placed.item.hidden {
        // black, for as long as it lasts
        poses = vec![Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 0.0 }; placed.item.length as usize];
        dress = Dress { size: dress.size, ..Dress::default() };
    }
    if placed.media.is_scene() {
        let first = placed.media.first;
        return Shot {
            file: folder.join("build").join(FILM),
            from: i64::from(first + placed.item.from),
            since: first,
            speed: 100,
            length: placed.item.length,
            until: Some(first + placed.media.frames),
            fills: true,
            dress,
            poses,
            change: None,
            blurs: Vec::new(),
        };
    }
    let kind = if placed.media.kind == Kind::Image { "jpg" } else { "mp4" };
    Shot {
        file: folder.join("web/clips").join(format!("{}.{kind}", placed.media.clip)),
        from: placed.item.from.into(),
        since: 0,
        speed: placed.item.speed.percent(),
        length: placed.item.length,
        until: None,
        fills: placed.item.fit == Fit::Fill,
        dress,
        poses,
        change: None,
        blurs,
    }
}

/// The whole main track, one shot after the other. Where an item goes over into the next, both are in one shot.
pub(super) fn shots(folder: &Path, timeline: &Timeline) -> Vec<Shot> {
    shots_with_blurs(folder, timeline, &HashMap::new())
}

/// The same, with the face blur boxes of every item, counted from its first picture.
fn shots_with_blurs(folder: &Path, timeline: &Timeline, blurs: &HashMap<String, Vec<BlurBox>>) -> Vec<Shot> {
    let (placed, crossings) = (timeline.placed(), timeline.crossings());
    let mut shots = Vec::new();
    let blurred = |part: &Placed| blurs.get(&part.item.id).cloned().unwrap_or_default();
    for part in placed.iter().filter(|part| part.item.track == Track::Main) {
        let whole = shot_with_blurs(folder, part, blurred(part));
        let before = crossings.iter().find(|crossing| crossing.second.item.id == part.item.id);
        let after = crossings.iter().find(|crossing| crossing.first.item.id == part.item.id);
        if let Some(crossing) = before {
            let (half, first) = (crossing.half, crossing.first);
            // a clip that is at its end stands still
            let until = (first.media.frames > 0 && !first.media.is_scene()).then(|| first.item.frames_of(first.media));
            let going = shot_with_blurs(folder, &first, blurred(&first));
            let going = Shot { until: going.until.or(until), ..going };
            let going = going.piece(i64::from(first.item.length - half), 2 * half);
            let change = Change { next: whole.piece(-i64::from(half), 2 * half), ways: crossing.poses().map(poses) };
            shots.push(Shot { change: Some(Box::new(change)), ..going });
        }
        let (start, end) = (before.map_or(0, |crossing| crossing.half), after.map_or(0, |crossing| crossing.half));
        let left = part.item.length - start - end;
        if left == part.item.length {
            shots.push(whole);
        } else if left > 0 {
            shots.push(whole.piece(start.into(), left));
        }
    }
    shots
}

/// Whether the second goes on in the same file where the first one ends.
fn is_one_piece(first: &Placed, second: &Placed) -> bool {
    // scenes that follow each other on the page are one piece too
    let is_same = first.media.id == second.media.id || first.media.is_scene() && second.media.is_scene();
    is_same
        && first.item.track == second.item.track
        && first.item.speed == second.item.speed
        && first.item.clear_voice == second.item.clear_voice
        && first.end() == second.start
        && first.media.first + first.item.from + first.item.length == second.media.first + second.item.from
}

/// How transitions at the ends of a part extend its sound and fade it in or out, in pictures.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct CrossingSound {
    pub has_before: bool,
    pub has_after: bool,
    /// Extra pictures read from the file before the cut.
    pub ext_in: u32,
    /// Extra pictures read from the file after the cut.
    pub ext_out: u32,
    /// Length of the equal-power fade-in over the crossing.
    pub blend_in: u32,
    /// Length of the equal-power fade-out over the crossing.
    pub blend_out: u32,
}

/// How blending transitions at either end of `part` affect its audio span and crossfade lengths.
pub(super) fn crossing_sound(part: &Placed, crossings: &[Crossing], end: u32) -> CrossingSound {
    let before = crossings.iter().find(|c| c.blend_sound && c.second.item.id == part.item.id);
    let after = crossings.iter().find(|c| c.blend_sound && c.first.item.id == part.item.id);
    let mut sound = CrossingSound::default();
    if let Some(c) = before {
        sound.has_before = true;
        let (cut, half) = (c.second.start, c.half);
        let ext_in = if c.way == Way::Black { 0 } else { half.min(part.item.from).min(cut) };
        let sound_end = part.start + part.moving();
        sound.ext_in = ext_in;
        sound.blend_in = (cut + half).min(sound_end).saturating_sub(cut - ext_in);
    }
    if let Some(c) = after {
        let (cut, half) = (c.first.end(), c.half);
        let sound_end = part.start + part.moving();
        if sound_end > cut.saturating_sub(half) {
            sound.has_after = true;
            let avail_after = part.item.frames_of(part.media).saturating_sub(part.item.from + part.moving());
            let ext_out =
                if c.way == Way::Black { 0 } else { half.min(avail_after).min(end.saturating_sub(sound_end)) };
            sound.ext_out = ext_out;
            sound.blend_out = (sound_end + ext_out).saturating_sub(cut.saturating_sub(half));
        }
    }
    sound
}

/// `side`: which sound of the page. `said`: the sentences in it.
fn arrangement(timeline: &Timeline, folder: &Path, side: Side, said: &[(u32, u32)]) -> Arrangement {
    let placed = timeline.placed();
    let crossings = timeline.crossings();
    let end = timeline.frames();
    let samples = |pictures: u32| u64::from(pictures) * u64::from(SAMPLES);
    let heard = placed.iter().filter(|part| part.is_heard() && part.start < end);
    let lowered: Option<Arc<[f32]>> = placed
        .iter()
        .any(|part| part.media.is_page_music())
        .then(|| lowered(&placed, folder, samples(end), samples).into());
    let quieter: Option<Arc<[f32]>> = placed
        .iter()
        .any(|part| part.item.steps_back)
        .then(|| under_speech(&placed, folder, samples(end), samples).into());
    let page = side.heard(folder, timeline.page_levels());
    let all_sped = AllSped::of(&placed, &crossings, end);
    let parts = heard.flat_map(|part| {
        let sped = all_sped.get(part);
        let span = crossing_sound(part, &crossings, end);
        let goes_on = !span.has_before && placed.iter().any(|other| other.is_heard() && is_one_piece(other, part));
        let is_continued = !span.has_after && placed.iter().any(|other| other.is_heard() && is_one_piece(part, other));
        let shift = shift(part, said, goes_on, is_continued);
        let early = if span.has_before {
            -i32::try_from(span.ext_in).unwrap_or(i32::MAX)
        } else {
            // nothing is heard before the video starts
            shift.start.max(-i32::try_from(part.start).unwrap_or(i32::MAX))
        };
        let late = if span.has_after { i32::try_from(span.ext_out).unwrap_or(i32::MAX) } else { shift.end };
        let start = part.start.saturating_add_signed(early);
        let length = part.moving().saturating_add_signed(late - early);
        let volumes = part.item.is_swelling().then(|| {
            let last = part.item.length - 1;
            let at = |picture: u32| part.item.loudness(part.media, picture.saturating_add_signed(early).min(last));
            (0..=length).map(at).collect()
        });
        let files = if let Some(sped) = sped {
            vec![(sped.file(&folder.join("build")), 1.0)]
        } else if part.media.is_scene() {
            page.clone()
        } else {
            let build = folder.join("build");
            let voice = if part.media.can_clear_voice() { part.item.clear_voice } else { ClearVoice::Off };
            let file = clear_voice::source_file(&build, &part.media.clip, voice);
            let file = if file.is_file() { file } else { build.join(format!("clip-{}.wav", part.media.clip)) };
            vec![(file, 1.0)]
        };
        let one = Part {
            start: samples(start),
            from: samples((part.media.first + part.item.from).saturating_add_signed(early))
                - samples(sped.map_or(0, |sped| sped.first)),
            length: samples(length.min(end.saturating_sub(start))),
            volume: part.item.volume,
            volumes,
            fade_in: samples(part.item.fade_in),
            fade_out: samples(match part.end().checked_sub(end) {
                // music that was made for a longer video does not just stop
                Some(1..) if part.media.is_page_music() => FPS.min((end - part.start) / 2),
                _ => part.item.fade_out.saturating_sub(part.item.length - part.moving()),
            }),
            blend_in: samples(span.blend_in),
            blend_out: samples(span.blend_out),
            envelope: if part.media.is_page_music() {
                lowered.clone()
            } else {
                quieter.clone().filter(|_| part.item.steps_back)
            },
            goes_on,
            is_continued,
            ..Part::default()
        };
        files.into_iter().filter(|(_, level)| *level > 0.0).map(move |(file, level)| {
            let volumes = one.volumes.as_ref().map(|volumes| volumes.iter().map(|volume| volume * level).collect());
            Part { file, volume: one.volume * level, volumes, ..one.clone() }
        })
    });
    Arrangement { parts: parts.collect(), length: samples(end), bleeps: redact::bleeps(&placed, end) }
}

/// What a file of a timeline shows.
fn shown(video: &Video) -> (Vec<Item>, Option<String>) {
    let items = video.timeline.known().map(|timeline| timeline.items.clone());
    (items.unwrap_or_default(), video.aspect.clone())
}

impl Maker {
    /// The user goes on while a file is made. Then it is finished, but does not show the video any more.
    pub(super) fn forget_export_if_changed(&self) {
        let exported = self.production.exported.lock().unwrap_or_else(PoisonError::into_inner).take();
        let Some(exported) = exported else { return };
        self.production.change(|video| {
            if shown(video) != exported {
                has_changed(video);
            }
        });
    }

    /// All that is heard of the timeline. `None`: this video has none. It blocks while the sound of a clip is made for
    /// another speed or clearer voice.
    pub fn arrangement(&self) -> Option<Arrangement> {
        let folder = self.production.folder();
        let drawn = self.drawn_timeline();
        let timeline = drawn.clone().or_else(|| self.production.read(|video| video.timeline.known().cloned()));
        self.make_clear_voice(timeline.as_ref());
        self.make_sped(timeline);
        self.production.read(|video| {
            Some(arrangement(drawn.as_ref().or(video.timeline.known())?, &folder, Side::Now, &ranges(&video.sentences)))
        })
    }

    /// What was heard before the change that waits for the user's yes.
    pub fn arrangement_before(&self) -> Option<Arrangement> {
        let folder = self.production.folder();
        let timeline = self.production.read(|video| Some(video.review.as_ref()?.arranged.as_ref()?.timeline.clone()));
        self.make_clear_voice(timeline.as_ref());
        self.make_sped(timeline);
        self.production.read(|video| {
            let before = video.review.as_ref()?.arranged.as_ref()?;
            Some(arrangement(&before.timeline, &folder, Side::Before, &ranges(&video.sentences)))
        })
    }

    /// Prepares clearer-voice files if needed. On failure, playback falls back to the original clip sound.
    fn make_clear_voice(&self, timeline: Option<&Timeline>) {
        let Some(timeline) = timeline else { return };
        if let Err(e) = clear_voice::make_clear_voice(timeline, &self.production.folder(), &Stop::default()) {
            takeworks_video::diagnostic!("clearer voice could not be made: {e:?}");
        }
    }

    /// Without its sound a clip is silent, and everything else is still heard.
    fn make_sped(&self, timeline: Option<Timeline>) {
        let Some(timeline) = timeline else { return };
        if let Err(e) = make_sped(&timeline, &self.production.folder(), &Stop::default()) {
            takeworks_video::diagnostic!("no sound at another speed: {e:?}");
        }
    }

    /// Whether there is something to export, or why not.
    pub(super) fn check_timeline(&self) -> Result<()> {
        self.production.read(|video| {
            let timeline = video.timeline.known().filter(|timeline| timeline.has_picture());
            let timeline = timeline.ok_or(Error::Refused("Put a clip or a photo on the timeline first"))?;
            let placed = timeline.placed();
            if placed.iter().any(|part| part.media.is_scene() && part.media.copy == Copy::Failed) {
                return Err(Error::Refused("A scene on the timeline is no longer in the video. Remove it first"));
            }
            if placed.iter().any(|part| part.media.copy == Copy::Failed) {
                return Err(Error::Refused("A file on the timeline could not be read. Remove it or try it again"));
            }
            if placed.iter().any(|part| part.media.copy == Copy::Running) {
                return Err(Error::Refused("Your files are still being prepared. Export in a moment"));
            }
            Ok(())
        })
    }

    /// Whether this video is made from its timeline and not from a page.
    pub(super) fn is_from_timeline(&self) -> bool {
        self.production.read(|video| {
            let Some(timeline) = video.timeline.known() else { return false };
            is_arranged(video) && !timeline.items.is_empty() || has_scenes(video) && !timeline.is_as_drawn()
        })
    }

    /// Makes the file from what is on the timeline now. Changes made meanwhile go into the next one.
    pub(super) async fn export_timeline(&self) -> Result<()> {
        if !self.has_timeline() {
            self.prepare_drawn().await?;
        }
        self.check_timeline()?;
        let (video, folder, target) = (self.video(), self.production.folder(), self.file());
        *self.production.exported.lock().unwrap_or_else(PoisonError::into_inner) = Some(shown(&video));
        let version = video.version;
        self.production.step("Mixing the sound");
        let production = self.production.clone();
        let maker = self.clone();
        let report = busy(move |stop| {
            let Some(timeline) = video.timeline.known() else { return Err(Error::NotRecorded("no timeline".into())) };
            let build = folder.join("build");
            fs::create_dir_all(&build)?;
            let previous = snapshot_previous_export(&folder, &target);
            // the mix of a page an agent drew is still needed for the next cut
            let sound = build.join("timeline.wav");
            clear_voice::make_clear_voice(timeline, &folder, stop)?;
            make_sped(timeline, &folder, stop)?;
            arrangement(timeline, &folder, Side::Now, &ranges(&video.sentences)).write(&sound, stop)?;
            production.step("Rendering 0%");
            let blurs = redact::face_blurs(timeline, &folder, stop);
            let shots = shots_with_blurs(&folder, timeline, &blurs);
            let frame = video.frame();
            let size = Size { width: frame.width, height: frame.height };
            let layers = maker.layers_with_blurs(timeline, frame, None, &blurs)?;
            let film = Film { shots: &shots, layers: &layers, size, work: &new_work(&folder)? };
            let cache = build.join("part-cache");
            film.draw_cached(&sound, &target, &cache, stop, &|done| {
                production.step(&format!("Rendering {:.0}%", done * 100.0))
            })?;
            remove_folder(&folder.join(WORK))?;
            production.step("Checking the file");
            finalize_export_verification(&folder, &target, previous.as_deref(), stop)
        })
        .await?;
        self.production.change(|video| {
            video.mp4 =
                Some(ExportedFile { version, mb: report.mb, warnings: report.warnings, ..ExportedFile::default() });
        });
        Ok(())
    }

    /// What the timeline takes from the page: its picture and its sound, as they are now.
    async fn prepare_drawn(&self) -> Result<()> {
        if self.production.read(|video| video.new_edits) {
            self.retake_photos().await?;
        }
        self.attach_edits()?;
        self.mix_effects().await?;
        self.prepare_page_sound().await?;
        self.prepare_page_film().await
    }

    /// Draws the picture for the list of videos again when the video starts with something else now.
    pub(super) fn draw_cover(&self) {
        let folder = self.production.folder();
        let first = self.production.read(|video| {
            let timeline = video.timeline.known().filter(|_| is_arranged(video))?;
            let placed = timeline.placed();
            let first = placed.first().filter(|p| p.item.track == Track::Main && p.media.copy == Copy::Ready)?;
            let shot = shot(&folder, first);
            let shot = Shot { length: 1, poses: settled(&shot.poses), ..shot };
            // what lies over it there, and only that, so that the picture is not drawn again for anything else
            let mut over = timeline.clone();
            let captions: Vec<String> = timeline
                .writings_at(0)
                .iter()
                .filter(|writing| writing.item.caption.is_some())
                .map(|writing| format!("{:?} {:?}", writing.text, writing.light))
                .collect();
            over.items.retain(|item| item.track != Track::Layer || item.start == 0);
            let layers: Vec<_> = over.layers().iter().map(|part| (part.item.clone(), part.media.copy)).collect();
            let key = format!("{shot:?} {} {layers:?} {captions:?}", video.frame().code);
            Some((shot, over, video.frame(), key))
        });
        let Some((shot, over, frame, key)) = first else { return };
        let production = self.production.clone();
        if production.cover.lock().unwrap_or_else(std::sync::PoisonError::into_inner).replace(key.clone()) == Some(key)
        {
            return;
        }
        let maker = self.clone();
        tokio::spawn(async move {
            let drawn = busy(move |stop| {
                let pictures = folder.join("shots");
                fs::create_dir_all(&pictures)?;
                let size = Size { width: frame.width, height: frame.height };
                let mut layers = maker.layers_on(&over, frame, Some(0))?;
                layers.iter_mut().for_each(|layer| layer.poses = settled(&layer.poses));
                Ok(shot.draw_first(size, (&layers, 0), &pictures.join(COVER), stop)?)
            });
            match drawn.await {
                Ok(()) => production.change(|_| ()),
                Err(e) => takeworks_video::diagnostic!("no picture for the list: {e}"),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use takeworks_programs::{Run, arguments};
    use takeworks_timeline::{Item, Media, Speed};

    use super::*;

    #[test]
    fn a_transition_changes_neither_the_length_nor_what_is_shown_beside_it() {
        let mut timeline = Timeline::default();
        for (clip, frames) in [("a", 100), ("b", 9), ("c", 60)] {
            let id = timeline.add_media(Media { clip: clip.into(), footage: clip.into(), frames, ..Media::default() });
            let add = serde_json::json!([{"do": "add", "media": id}]);
            timeline.apply(&serde_json::from_value::<Vec<_>>(add).unwrap(), None).unwrap();
        }
        let ids: Vec<String> = timeline.items.iter().map(|item| item.id.clone()).collect();
        let change = serde_json::json!([
            {"do": "trim", "id": ids[0], "from": 10, "length": 80},
            {"do": "transition", "ids": [ids[1], ids[2]], "way": "fade", "length": 20},
        ]);
        timeline.apply(&serde_json::from_value::<Vec<_>>(change).unwrap(), None).unwrap();
        let shots = shots(Path::new(""), &timeline);
        assert_eq!(shots.iter().map(|shot| shot.length).sum::<u32>(), timeline.frames());
        // first picture, length, and the first picture of the one that comes
        let seen: Vec<_> =
            shots.iter().map(|shot| (shot.from, shot.length, shot.change.as_ref().map(|c| c.next.from))).collect();
        assert_eq!(seen, [(10, 76, None), (86, 8, Some(-4)), (4, 1, None), (5, 8, Some(-4)), (4, 56, None)]);
    }

    #[test]
    fn face_blur_boxes_reach_the_shot_and_are_cut_with_it() {
        let mut timeline = Timeline::default();
        let id = timeline.add_media(Media { clip: "a".into(), footage: "a".into(), frames: 100, ..Media::default() });
        let add = serde_json::json!([{"do": "add", "media": id}]);
        timeline.apply(&serde_json::from_value::<Vec<_>>(add).unwrap(), None).unwrap();
        let item = timeline.items[0].id.clone();
        let box_ = BlurBox { start_frame: 10, end_frame: 60, x: 20, y: 30, width: 100, height: 100, strength: 0.6 };
        let mut blurs = HashMap::new();
        blurs.insert(item.clone(), vec![box_]);
        let found = shots_with_blurs(Path::new(""), &timeline, &blurs);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].blurs, vec![box_]);
        // a piece of the shot keeps only the part of the box that falls inside it, moved to its own pictures
        let piece = found[0].piece(20, 50);
        assert_eq!(piece.blurs.len(), 1);
        assert_eq!((piece.blurs[0].start_frame, piece.blurs[0].end_frame), (0, 40));
        // the same without a blur map: no boxes
        assert!(shots(Path::new(""), &timeline).iter().all(|shot| shot.blurs.is_empty()));
    }

    /// How loud each second of a mix is.
    fn levels(mix: &Arrangement) -> Vec<f64> {
        let bytes = mix.read(44, u64::MAX).unwrap();
        let samples: Vec<f64> =
            bytes.as_chunks::<2>().0.iter().map(|s| f64::from(i16::from_le_bytes(*s)) / 32768.0).collect();
        let loud = |second: &[f64]| (second.iter().map(|s| s * s).sum::<f64>() / second.len() as f64).sqrt();
        samples.chunks(96_000).map(loud).collect()
    }

    /// How often a second of a mix goes up through nothing in a second: how high a tone is.
    fn height(mix: &Arrangement, from: f64, to: f64) -> f64 {
        let place = |second: f64| 44 + (second * 48_000.0) as u64 * 4;
        let bytes = mix.read(place(from), place(to)).unwrap();
        let samples: Vec<i16> = bytes.as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        samples.windows(2).filter(|pair| pair[0] < 0 && pair[1] >= 0).count() as f64 / (to - from)
    }

    #[test]
    fn a_voice_stays_as_high_and_on_time_at_every_speed() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let stop = Stop::default();
        fs::create_dir_all(folder.join("build")).unwrap();
        // 500 Hz, and silence but for a fifth of a second in the middle of every two
        let tone = "aevalsrc='0.4*sin(2*PI*500*t)*between(mod(t,2),0.9,1.1)':s=48000:d=100";
        let source = folder.join("build/clip-talk.wav");
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", tone, "-ac", "2", &source]).wait(&stop).unwrap();
        let media = Media { id: "talk".into(), clip: "talk".into(), frames: 3000, sound: true, ..Media::default() };
        for times in [0.25, 0.6, 1.5, 2.0, 3.7] {
            let speed = Speed::of(times);
            // from second 60 of the file on, cut in two
            let from = (1800.0 / times) as u32;
            let half =
                |from| Item { id: "i".into(), media: "talk".into(), from, length: 120, speed, ..Item::default() };
            let timeline = Timeline {
                media: vec![media.clone()],
                items: vec![half(from), half(from + 120)],
                ..Timeline::default()
            };
            make_sped(&timeline, folder, &stop).unwrap();
            let mix = arrangement(&timeline, folder, Side::Now, &[]);
            assert!(mix.parts[0].is_continued && mix.parts[1].goes_on);
            // each beep is in the middle of its two seconds
            let bytes = mix.read(44, u64::MAX).unwrap();
            let samples = bytes.as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs());
            let loud: Vec<bool> = samples.map(|sample| sample > 4000).collect();
            let first = loud.iter().position(|is_loud| *is_loud).unwrap() as f64 / 48_000.0;
            // slower, its edges get softer, but its middle stays where it was
            let quiet =
                loud[(first * 48_000.0) as usize..].chunks(2400).position(|some| !some.contains(&true)).unwrap();
            let middle = first + quiet as f64 / 40.0;
            let meant = 1.0 / times - (f64::from(from) / 30.0 - 60.0 / times);
            assert!((middle - meant).abs() < 0.04, "at {times}: {middle} and not {meant}");
            let tall = height(&mix, middle - 0.02, middle + 0.02);
            assert!((tall - 500.0).abs() < 30.0, "at {times}: {tall} Hz");
        }
        // one that nothing uses goes after a while, not at once
        let made = || fs::read_dir(folder.join("build")).unwrap().count();
        assert_eq!(made(), 6);
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
        for file in fs::read_dir(folder.join("build")).unwrap().flatten() {
            fs::File::options().write(true).open(file.path()).unwrap().set_modified(old).unwrap();
        }
        let timeline = Timeline {
            items: vec![Item { media: "talk".into(), length: 60, speed: Speed::of(2.0), ..Item::default() }],
            media: vec![media],
            ..Timeline::default()
        };
        make_sped(&timeline, folder, &stop).unwrap();
        assert_eq!(made(), 2);
    }

    #[test]
    fn music_steps_back_only_while_somebody_speaks() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let stop = Stop::default();
        for name in ["build", "web/clips"] {
            fs::create_dir_all(folder.join(name)).unwrap();
        }
        // the clip is heard from second 2 to second 4 of its 6
        let sounds = [
            ("talk", "0.3*sin(1200*t)*between(t,2,4)"),
            ("quiet", "0.08*sin(1200*t)*between(t,2,4)"),
            ("noise", "0.01*sin(1200*t)"),
            ("song", "0.1*sin(3000*t)"),
        ];
        for (name, tone) in sounds {
            let source = folder.join(format!("{name}-source.wav"));
            let tone = format!("aevalsrc='{tone}':s=48000:d=6");
            Run::ffmpeg(arguments!["-f", "lavfi", "-i", tone, &source]).wait(&stop).unwrap();
            let kind = takeworks_library::FootageKind::Audio;
            let whole = takeworks_media::Whole { source: &source, kind, seconds: 6.0, video: folder, clip: name };
            whole.copy_sound(&stop).unwrap();
            whole.finish(&stop).unwrap();
        }
        let media = |name: &str, kind| Media {
            id: name.into(),
            clip: name.into(),
            kind,
            frames: 180,
            sound: true,
            copy: Copy::Ready,
            ..Media::default()
        };
        let item = |name: &str, track, steps_back| Item {
            id: name.into(),
            media: name.into(),
            length: 180,
            track,
            steps_back,
            ..Item::default()
        };
        let mix = |steps_back, talks: bool, clip: &str| {
            let mut talk = item(clip, Track::Main, false);
            talk.muted = !talks;
            let timeline = Timeline {
                media: vec![media(clip, Kind::Video), media("song", Kind::Audio)],
                items: vec![talk, item("song", Track::Music, steps_back)],
                ..Timeline::default()
            };
            arrangement(&timeline, folder, Side::Now, &[])
        };
        // only the song, as it is in the mix
        let song = |steps_back, talks, clip| {
            let mut mix = mix(steps_back, talks, clip);
            mix.parts.retain(|part| part.file.ends_with("clip-song.wav"));
            levels(&mix)
        };
        let (usual, quieter) = (song(false, true, "talk"), song(true, true, "talk"));
        let parts: Vec<f64> = quieter.iter().zip(&usual).map(|(now, usual)| now / usual).collect();
        assert!((parts[0] - 1.0).abs() < 0.01 && (parts[5] - 1.0).abs() < 0.01, "{parts:?}");
        assert!(parts[3] > 0.2 && parts[3] < 0.6, "{parts:?}");
        // somebody who was recorded quietly is heard too, and noise alone is nobody
        let third = |clip| song(true, true, clip)[3] / usual[3];
        assert!(third("quiet") < 0.6 && third("noise") > 0.95, "{} {}", third("quiet"), third("noise"));
        // a clip that is played twice as fast speaks from second 1 to second 2
        let mut fast = mix(true, true, "talk");
        fast.parts.clear();
        let mut talk = item("talk", Track::Main, false);
        (talk.speed, talk.length) = (Speed::of(2.0), 90);
        let timeline = Timeline {
            media: vec![media("talk", Kind::Video), media("song", Kind::Audio)],
            items: vec![
                talk,
                Item { id: "rest".into(), muted: true, ..item("talk", Track::Main, false) },
                item("song", Track::Music, true),
            ],
            ..Timeline::default()
        };
        let mut mix = arrangement(&timeline, folder, Side::Now, &[]);
        mix.parts.retain(|part| part.file.ends_with("clip-song.wav"));
        let parts: Vec<f64> = levels(&mix).iter().zip(&usual).map(|(now, usual)| now / usual).collect();
        assert!(parts[1] < 0.8 && parts[4] > 0.99 && parts[5] > 0.99, "{parts:?}");
        // a clip that is muted does not count
        assert!(song(true, false, "talk").iter().zip(&usual).all(|(now, usual)| (now / usual - 1.0).abs() < 0.01));
    }

    #[test]
    fn clearer_voice_caches_once_and_keeps_exact_time_at_every_speed() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let stop = Stop::default();
        let build = folder.join("build");
        fs::create_dir_all(&build).unwrap();
        // 500 Hz bursts at t=1.0s, 3.0s, 5.0s + 60 Hz rumble + steady hum
        let expr = "aevalsrc='0.35*sin(2*PI*500*t)*between(mod(t,2),0.9,1.1)+0.02*sin(2*PI*60*t)':s=48000:d=8";
        let source = build.join("clip-talk.wav");
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", expr, "-ac", "2", "-c:a", "pcm_s16le", &source])
            .wait(&stop)
            .unwrap();
        let orig_bytes = fs::read(&source).unwrap();
        let media = Media {
            id: "talk".into(),
            kind: Kind::Video,
            clip: "talk".into(),
            footage: "f-1".into(),
            frames: 240,
            sound: true,
            ..Media::default()
        };

        // Split clip with same clear_voice shares one cached file with zero click seam
        let mut a = Item {
            id: "i1".into(),
            media: "talk".into(),
            from: 0,
            length: 90,
            clear_voice: ClearVoice::Normal,
            ..Item::default()
        };
        let mut b = Item {
            id: "i2".into(),
            media: "talk".into(),
            from: 90,
            length: 90,
            clear_voice: ClearVoice::Normal,
            ..Item::default()
        };
        let timeline =
            Timeline { media: vec![media.clone()], items: vec![a.clone(), b.clone()], ..Timeline::default() };
        clear_voice::make_clear_voice(&timeline, folder, &stop).unwrap();
        let cached = clear_voice::source_file(&build, "talk", ClearVoice::Normal);
        assert!(cached.is_file());
        let first_mtime = fs::metadata(&cached).unwrap().modified().unwrap();
        // Original file is never modified
        assert_eq!(fs::read(&source).unwrap(), orig_bytes);

        let mix = arrangement(&timeline, folder, Side::Now, &[]);
        assert_eq!(mix.parts[0].file, cached);
        assert_eq!(mix.parts[1].file, cached);
        assert!(mix.parts[0].is_continued && mix.parts[1].goes_on);

        // Running again reuses the cached file without rewriting it
        clear_voice::make_clear_voice(&timeline, folder, &stop).unwrap();
        assert_eq!(fs::metadata(&cached).unwrap().modified().unwrap(), first_mtime);

        // Different clear_voice across a split disables is_one_piece so a soft ramp avoids a click
        b.clear_voice = ClearVoice::Off;
        let diff_mix = arrangement(
            &Timeline { media: vec![media.clone()], items: vec![a.clone(), b], ..Timeline::default() },
            folder,
            Side::Now,
            &[],
        );
        assert!(!diff_mix.parts[0].is_continued && !diff_mix.parts[1].goes_on);
        assert_eq!(diff_mix.parts[1].file, source);

        // Clearer voice + non-1x speed keeps bursts on time
        for times in [0.6, 1.5, 2.0] {
            a.speed = Speed::of(times);
            a.length = (240.0 / times).floor() as u32;
            let tl = Timeline { media: vec![media.clone()], items: vec![a.clone()], ..Timeline::default() };
            clear_voice::make_clear_voice(&tl, folder, &stop).unwrap();
            make_sped(&tl, folder, &stop).unwrap();
            let mix = arrangement(&tl, folder, Side::Now, &[]);
            assert!(
                mix.parts[0]
                    .file
                    .to_string_lossy()
                    .contains(&format!("{}@", clear_voice::source_stem("", ClearVoice::Normal))),
                "{:?}",
                mix.parts[0].file
            );
            let bytes = mix.read(44, u64::MAX).unwrap();
            let samples: Vec<u16> =
                bytes.as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]]).unsigned_abs()).collect();
            let peak = *samples.iter().max().unwrap();
            let loud: Vec<bool> = samples.iter().map(|s| *s > peak / 3).collect();
            let first = loud.iter().position(|is_loud| *is_loud).unwrap() as f64 / 48_000.0;
            let quiet =
                loud[(first * 48_000.0) as usize..].chunks(2400).position(|some| !some.contains(&true)).unwrap();
            let middle = first + quiet as f64 / 40.0;
            let meant = 1.0 / times;
            assert!((middle - meant).abs() < 0.04, "clear_voice at {times}x: {middle:.3}s vs {meant:.3}s");
        }
    }

    #[test]
    fn a_bleep_on_the_timeline_is_heard_in_the_mix_and_keeps_its_length() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let stop = Stop::default();
        fs::create_dir_all(folder.join("build")).unwrap();
        let source = folder.join("build/clip-talk.wav");
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='0.35*sin(2*PI*300*t)':s=48000:d=4",
            "-ac",
            "2",
            &source
        ])
        .wait(&stop)
        .unwrap();
        let media = Media { id: "talk".into(), clip: "talk".into(), frames: 120, sound: true, ..Media::default() };
        let item = Item { id: "i1".into(), media: "talk".into(), length: 120, ..Item::default() };
        let mut timeline = Timeline { media: vec![media], items: vec![item], ..Timeline::default() };
        let before = arrangement(&timeline, folder, Side::Now, &[]);
        assert!(before.bleeps.is_empty());
        timeline
            .apply(
                &[takeworks_timeline::Command::Bleep {
                    ranges: vec![takeworks_timeline::CutSpan::new(30, 60)],
                    style: takeworks_timeline::BleepStyle::Tone,
                    ids: Vec::new(),
                    clear: false,
                }],
                None,
            )
            .unwrap();
        let bleeped = arrangement(&timeline, folder, Side::Now, &[]);
        assert_eq!(bleeped.length, before.length, "the bleep never changes the length");
        assert_eq!(bleeped.bleeps.len(), 1);
        assert!((height(&bleeped, 0.2, 0.8) - 300.0).abs() < 20.0, "before the bleep it is the clip");
        assert!((height(&bleeped, 1.2, 1.8) - 1000.0).abs() < 30.0, "inside the bleep it is a 1 kHz tone");
        assert!((height(&bleeped, 2.2, 2.8) - 300.0).abs() < 20.0, "after it the clip is back");
        assert!((height(&before, 1.2, 1.8) - 300.0).abs() < 20.0);
    }

    #[test]
    fn a_word_cut_fades_softly_and_restoring_rejoins_without_a_seam() {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        fs::create_dir_all(folder.join("build")).unwrap();
        let wav = folder.join("build/clip-talk.wav");
        // Constant 0.5 DC signal: a hard cut would jump by ~16384; a 4 ms soft ramp keeps steps tiny.
        let stop = Stop::default();
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", "aevalsrc='0.5':s=48000:d=4", "-ac", "2", &wav])
            .wait(&stop)
            .unwrap();
        let media = Media { id: "m1".into(), clip: "talk".into(), frames: 120, sound: true, ..Media::default() };
        let mut timeline = Timeline {
            media: vec![media],
            items: vec![Item { id: "i1".into(), media: "m1".into(), length: 120, ..Item::default() }],
            next: 1,
            ..Timeline::default()
        };
        let cut = takeworks_timeline::Command::CutWords { ranges: vec![takeworks_timeline::CutSpan::new(30, 60)] };
        timeline.apply(&[cut], None).unwrap();
        let mix = arrangement(&timeline, folder, Side::Now, &[]);
        assert_eq!(mix.parts.len(), 2);
        assert!(!mix.parts[0].is_continued && !mix.parts[1].goes_on, "cut boundary gets soft 4 ms fade");
        let bytes = mix.read(44, u64::MAX).unwrap();
        let left: Vec<i16> = bytes.as_chunks::<4>().0.iter().map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        let boundary = 30 * 1600;
        let max_step = left[boundary - 250..boundary + 250]
            .windows(2)
            .map(|w| (i32::from(w[1]) - i32::from(w[0])).abs())
            .max()
            .unwrap();
        assert!(max_step < 200 && left[boundary].abs() < 200, "no click at cut: max_step={max_step}");

        // Restoring the cut joins the two pieces seamlessly again.
        let restore = takeworks_timeline::restore_cut(&timeline, "i1", 60).unwrap();
        timeline.apply(&restore, None).unwrap();
        let joined = arrangement(&timeline, folder, Side::Now, &[]);
        assert!(joined.parts[0].is_continued && joined.parts[1].goes_on, "restored seam is continuous");
    }

    /// RMS level of the left channel in consecutive 10 ms (480-sample) windows starting at `start_ms`.
    fn levels_10ms(mix: &Arrangement, start_ms: usize, windows: usize) -> Vec<f64> {
        let bytes = mix.read(44, u64::MAX).unwrap();
        let left: Vec<f64> =
            bytes.as_chunks::<4>().0.iter().map(|s| f64::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0).collect();
        (0..windows)
            .map(|w| {
                let from = (start_ms + w * 10) * 48;
                let to = (from + 480).min(left.len());
                let slice = &left[from.min(left.len())..to];
                if slice.is_empty() {
                    0.0
                } else {
                    (slice.iter().map(|s| s * s).sum::<f64>() / slice.len() as f64).sqrt()
                }
            })
            .collect()
    }

    /// Makes a stereo 48 kHz sine wave WAV inside `folder/build/clip-<name>.wav`.
    fn make_tone(folder: &Path, name: &str, hz: f64, amp: f64, seconds: u32) {
        let stop = Stop::default();
        let build = folder.join("build");
        fs::create_dir_all(&build).unwrap();
        let wav = build.join(format!("clip-{name}.wav"));
        let expr = format!("aevalsrc='{amp}*sin(2*PI*{hz}*t)':s=48000:d={seconds}");
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", expr, "-ac", "2", "-c:a", "pcm_s16le", &wav]).wait(&stop).unwrap();
    }

    #[test]
    fn transition_blends_sound_with_equal_power_and_handles() {
        use takeworks_timeline::Transition;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        make_tone(folder, "a", 400.0, 0.4, 6);
        make_tone(folder, "b", 900.0, 0.4, 6);
        let media = |id: &str, frames| Media {
            id: id.into(),
            clip: id.into(),
            kind: Kind::Video,
            frames,
            sound: true,
            ..Media::default()
        };
        let make_tl = |blend_sound, a_frames, b_from| Timeline {
            media: vec![media("a", a_frames), media("b", 180)],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, ..Item::default() },
                Item {
                    id: "i2".into(),
                    media: "b".into(),
                    from: b_from,
                    length: 90,
                    transition: Some(Transition { way: Way::Fade, length: 16, blend_sound }),
                    ..Item::default()
                },
            ],
            ..Timeline::default()
        };

        // Full handles on both sides: cut at 3000 ms, crossing [2733 ms .. 3267 ms] (16 frames = 533 ms).
        let before_tl = make_tl(false, 180, 60);
        let after_tl = make_tl(true, 180, 60);
        assert_eq!(before_tl.frames(), 180);
        assert_eq!(after_tl.frames(), 180);

        let mix_before = arrangement(&before_tl, folder, Side::Now, &[]);
        let mix_after = arrangement(&after_tl, folder, Side::Now, &[]);
        assert_eq!(mix_before.length, mix_after.length);
        // Before: hard cut at frame 90, no blend.
        assert_eq!((mix_before.parts[0].length, mix_before.parts[0].blend_out), (90 * 1600, 0));
        assert_eq!((mix_before.parts[1].start, mix_before.parts[1].blend_in), (90 * 1600, 0));
        // After: extends 8 frames past cut on A and 8 frames before cut on B, exact 16-frame crossing.
        assert_eq!((mix_after.parts[0].length, mix_after.parts[0].blend_out), (98 * 1600, 16 * 1600));
        assert_eq!(
            (mix_after.parts[1].start, mix_after.parts[1].from, mix_after.parts[1].blend_in),
            (82 * 1600, 52 * 1600, 16 * 1600)
        );

        let win_before = levels_10ms(&mix_before, 2650, 70);
        let win_after = levels_10ms(&mix_after, 2650, 70);
        // Also measure clip A and clip B individually inside the blended mix to verify each equal-power curve.
        let mut only_a_mix = mix_after.clone();
        only_a_mix.parts.truncate(1);
        let mut only_b_mix = mix_after.clone();
        only_b_mix.parts.remove(0);
        let win_a = levels_10ms(&only_a_mix, 2650, 70);
        let win_b = levels_10ms(&only_b_mix, 2650, 70);
        let steady = win_before[0];
        eprintln!("--- 10ms RMS across Fade crossing (cut=3000ms, crossing=2733..3267ms) ---");
        for i in 0..win_before.len() {
            let ms = 2650 + i * 10;
            let db_b = 20.0 * win_before[i].max(1e-6).log10();
            let db_a = 20.0 * win_after[i].max(1e-6).log10();
            eprintln!(
                "{ms:4}ms: before={:.4} ({db_b:6.2} dBFS)  after={:.4} ({db_a:6.2} dBFS)  [A={:.4} B={:.4}]",
                win_before[i], win_after[i], win_a[i], win_b[i]
            );
        }
        // Before has a sharp dip right at the 3000 ms cut (window index 34/35).
        let before_min = win_before[33..37].iter().copied().fold(f64::INFINITY, f64::min);
        assert!(before_min < steady * 0.9, "expected cut dip before: {before_min:.4} vs {steady:.4}");
        // After stays flat within 5% across every 10 ms window of the crossing while A fades out and B fades in.
        for (i, &r) in win_after.iter().enumerate() {
            assert!((r - steady).abs() / steady < 0.05, "after window {}ms: {r:.4} vs {steady:.4}", 2650 + i * 10);
        }
        let mid_a = win_a[35];
        let mid_b = win_b[35];
        assert!((mid_a - steady * std::f64::consts::FRAC_1_SQRT_2).abs() < 0.015, "mid_a={mid_a:.4}");
        assert!((mid_b - steady * std::f64::consts::FRAC_1_SQRT_2).abs() < 0.015, "mid_b={mid_b:.4}");

        // No handle on A (file ends at cut) and no handle on B (from=0): fades cleanly over available half.
        let no_handles = arrangement(&make_tl(true, 90, 0), folder, Side::Now, &[]);
        assert_eq!((no_handles.parts[0].length, no_handles.parts[0].blend_out), (90 * 1600, 8 * 1600));
        assert_eq!(
            (no_handles.parts[1].start, no_handles.parts[1].from, no_handles.parts[1].blend_in),
            (90 * 1600, 0, 8 * 1600)
        );
        // Handle only on B: A fades out over [82..90), B fades in over [82..98) so there is no silence gap.
        let only_b = arrangement(&make_tl(true, 90, 60), folder, Side::Now, &[]);
        assert_eq!((only_b.parts[0].length, only_b.parts[0].blend_out), (90 * 1600, 8 * 1600));
        assert_eq!((only_b.parts[1].start, only_b.parts[1].blend_in), (82 * 1600, 16 * 1600));
        let only_b_win = levels_10ms(&only_b, 2740, 50);
        assert!(only_b_win.iter().all(|&r| r > steady * 0.5), "no silence gap when one side ends: {only_b_win:?}");
    }

    #[test]
    fn transition_through_black_hits_silence_at_the_middle() {
        use takeworks_timeline::Transition;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        make_tone(folder, "a", 400.0, 0.4, 6);
        make_tone(folder, "b", 900.0, 0.4, 6);
        let media = |id: &str| Media {
            id: id.into(),
            clip: id.into(),
            kind: Kind::Video,
            frames: 180,
            sound: true,
            ..Media::default()
        };
        let tl = Timeline {
            media: vec![media("a"), media("b")],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, ..Item::default() },
                Item {
                    id: "i2".into(),
                    media: "b".into(),
                    from: 60,
                    length: 90,
                    transition: Some(Transition { way: Way::Black, length: 16, blend_sound: true }),
                    ..Item::default()
                },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&tl, folder, Side::Now, &[]);
        // Black never extends beyond the cut: first fades out in first half, second fades in during second half.
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (90 * 1600, 8 * 1600));
        assert_eq!((mix.parts[1].start, mix.parts[1].from, mix.parts[1].blend_in), (90 * 1600, 60 * 1600, 8 * 1600));
        let wins = levels_10ms(&mix, 2700, 60);
        let steady = wins[0];
        eprintln!("--- 10ms RMS across Black crossing (cut=3000ms, crossing=2733..3267ms) ---");
        for (i, &r) in wins.iter().enumerate() {
            let ms = 2700 + i * 10;
            let db = 20.0 * r.max(1e-6).log10();
            eprintln!("{ms:4}ms: black={r:.4} ({db:6.2} dBFS)");
        }
        assert!(steady > 0.15 && wins[59] > steady * 0.95);
        // Right at 3000 ms (index 29..31 = 2990..3010 ms), audio fades to near silence.
        assert!(wins[29] < steady * 0.15 && wins[30] < steady * 0.15, "midpoint not silent: {:?}", &wins[27..33]);
    }

    #[test]
    fn transition_sound_handles_muted_clips_photos_drawn_scenes_and_own_fades() {
        use takeworks_timeline::Transition;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        make_tone(folder, "a", 400.0, 0.4, 6);
        make_tone(folder, "b", 900.0, 0.4, 6);
        make_tone(folder, "page-sound", 600.0, 0.4, 8);
        let vid = |id: &str| Media {
            id: id.into(),
            clip: id.into(),
            kind: Kind::Video,
            frames: 180,
            sound: true,
            ..Media::default()
        };
        let fade = Some(Transition { way: Way::Fade, length: 16, blend_sound: true });

        // 1. Muted clip on the right: audible left clip extends and fades out over the crossing.
        let muted_right = Timeline {
            media: vec![vid("a"), vid("b")],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, ..Item::default() },
                Item {
                    id: "i2".into(),
                    media: "b".into(),
                    from: 60,
                    length: 90,
                    muted: true,
                    transition: fade,
                    ..Item::default()
                },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&muted_right, folder, Side::Now, &[]);
        assert_eq!(mix.parts.len(), 1);
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (98 * 1600, 16 * 1600));
        let wins = levels_10ms(&mix, 2700, 60);
        let steady = wins[0];
        assert!(
            steady > 0.15 && wins[30] > steady * 0.6 && wins[30] < steady * 0.8 && wins[59] < 0.01,
            "muted right: {wins:?}"
        );

        // Muted clip on the left: audible right clip extends backward and fades in over the crossing.
        let muted_left = Timeline {
            media: vec![vid("a"), vid("b")],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, muted: true, ..Item::default() },
                Item { id: "i2".into(), media: "b".into(), from: 60, length: 90, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&muted_left, folder, Side::Now, &[]);
        assert_eq!(mix.parts.len(), 1);
        assert_eq!((mix.parts[0].start, mix.parts[0].from, mix.parts[0].blend_in), (82 * 1600, 52 * 1600, 16 * 1600));

        // 2. Photo on the right and on the left: audible clip fades smoothly over the crossing.
        let photo = Media {
            id: "ph".into(),
            clip: "ph".into(),
            kind: Kind::Image,
            frames: 0,
            sound: false,
            ..Media::default()
        };
        let vid_to_photo = Timeline {
            media: vec![vid("a"), photo.clone()],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, ..Item::default() },
                Item { id: "i2".into(), media: "ph".into(), length: 90, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&vid_to_photo, folder, Side::Now, &[]);
        assert_eq!(mix.parts.len(), 1);
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (98 * 1600, 16 * 1600));

        let photo_to_vid = Timeline {
            media: vec![photo, vid("b")],
            items: vec![
                Item { id: "i1".into(), media: "ph".into(), length: 90, ..Item::default() },
                Item { id: "i2".into(), media: "b".into(), from: 60, length: 90, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&photo_to_vid, folder, Side::Now, &[]);
        assert_eq!(mix.parts.len(), 1);
        assert_eq!((mix.parts[0].start, mix.parts[0].blend_in), (82 * 1600, 16 * 1600));

        // 3. Drawn scenes: untrimmed scenes never bleed into each other; trimmed scenes use their own handles;
        //    held scenes whose audio already finished before the crossing are untouched.
        let scene = |id: &str, first, frames| Media {
            id: id.into(),
            kind: Kind::Scene,
            first,
            frames,
            sound: true,
            ..Media::default()
        };
        let untrimmed_scenes = Timeline {
            media: vec![scene("s1", 0, 90), scene("s2", 90, 90)],
            items: vec![
                Item { id: "i1".into(), media: "s1".into(), from: 0, length: 90, ..Item::default() },
                Item { id: "i2".into(), media: "s2".into(), from: 0, length: 90, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&untrimmed_scenes, folder, Side::Now, &[]);
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (90 * 1600, 8 * 1600));
        assert_eq!((mix.parts[1].start, mix.parts[1].from, mix.parts[1].blend_in), (90 * 1600, 90 * 1600, 8 * 1600));

        let trimmed_scenes = Timeline {
            media: vec![scene("s1", 0, 90), scene("s2", 90, 90)],
            items: vec![
                Item { id: "i1".into(), media: "s1".into(), from: 0, length: 70, ..Item::default() },
                Item { id: "i2".into(), media: "s2".into(), from: 20, length: 70, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&trimmed_scenes, folder, Side::Now, &[]);
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (78 * 1600, 16 * 1600));
        assert_eq!((mix.parts[1].start, mix.parts[1].from, mix.parts[1].blend_in), (62 * 1600, 102 * 1600, 16 * 1600));

        let held_scene = Timeline {
            media: vec![scene("s1", 0, 60), scene("s2", 60, 90)],
            items: vec![
                Item { id: "i1".into(), media: "s1".into(), from: 0, length: 90, ..Item::default() },
                Item { id: "i2".into(), media: "s2".into(), from: 0, length: 90, transition: fade, ..Item::default() },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&held_scene, folder, Side::Now, &[]);
        assert_eq!((mix.parts[0].length, mix.parts[0].blend_out), (60 * 1600, 0));
        assert_eq!((mix.parts[1].start, mix.parts[1].blend_in), (90 * 1600, 8 * 1600));

        // 4. Own fades combine smoothly with transition blending.
        let own_fades = Timeline {
            media: vec![vid("a"), vid("b")],
            items: vec![
                Item { id: "i1".into(), media: "a".into(), from: 0, length: 90, fade_out: 24, ..Item::default() },
                Item {
                    id: "i2".into(),
                    media: "b".into(),
                    from: 60,
                    length: 90,
                    fade_in: 24,
                    transition: fade,
                    ..Item::default()
                },
            ],
            ..Timeline::default()
        };
        let mix = arrangement(&own_fades, folder, Side::Now, &[]);
        assert_eq!((mix.parts[0].fade_out, mix.parts[0].blend_out), (24 * 1600, 16 * 1600));
        assert_eq!((mix.parts[1].fade_in, mix.parts[1].blend_in), (24 * 1600, 16 * 1600));
        let wins = levels_10ms(&mix, 2700, 60);
        // With both own fades (24 frames) and equal-power blend, midpoint is audibly softer than full steady state.
        let steady = 0.2;
        assert!(wins[30] > 0.03 && wins[30] < steady * 0.6, "own fades + blend mid={:.4}", wins[30]);
    }

    #[test]
    fn transition_sound_works_at_every_speed_and_with_clearer_voice() {
        use takeworks_timeline::Transition;
        let home = tempfile::tempdir().unwrap();
        let folder = home.path();
        let stop = Stop::default();
        // 80s clips so even 4x speed has > 600 frames and 0.25x / 0.5x cross the 1800-frame PIECE boundary!
        make_tone(folder, "a", 400.0, 0.4, 80);
        make_tone(folder, "b", 900.0, 0.4, 80);
        let media = |id: &str| Media {
            id: id.into(),
            clip: id.into(),
            footage: id.into(),
            kind: Kind::Video,
            frames: 2400,
            sound: true,
            ..Media::default()
        };
        let fade = Some(Transition { way: Way::Fade, length: 16, blend_sound: true });

        // Test speeds from 0.25x to 4x, including a clip starting right on PIECE=1800 where ext_in=8 crosses below 1800.
        for times in [0.25, 0.5, 1.5, 2.0, 4.0] {
            let speed = Speed::of(times);
            let (a_from, b_from) = if times <= 1.0 { (1710, 1800) } else { (60, 60) };
            let tl = Timeline {
                media: vec![media("a"), media("b")],
                items: vec![
                    Item { id: "i1".into(), media: "a".into(), from: a_from, length: 90, speed, ..Item::default() },
                    Item {
                        id: "i2".into(),
                        media: "b".into(),
                        from: b_from,
                        length: 90,
                        speed,
                        transition: fade,
                        ..Item::default()
                    },
                ],
                ..Timeline::default()
            };
            make_sped(&tl, folder, &stop).unwrap();
            let mix = arrangement(&tl, folder, Side::Now, &[]);
            assert_eq!(mix.parts[0].blend_out, 16 * 1600, "at {times}x");
            assert_eq!(mix.parts[1].blend_in, 16 * 1600, "at {times}x");
            let wins = levels_10ms(&mix, 2740, 50);
            let steady = 0.2;
            // Every 10 ms window across the crossing has real blended audio near steady state (no underflow or EOF drop).
            assert!(
                wins.iter().all(|&r| (r - steady).abs() / steady < 0.15),
                "at {times}x: unexpected level drop across crossing: {wins:?}"
            );
        }

        // Clearer voice + transition (at 1x and at 2x speed).
        for times in [1.0, 2.0] {
            let speed = Speed::of(times);
            let tl = Timeline {
                media: vec![media("a"), media("b")],
                items: vec![
                    Item {
                        id: "i1".into(),
                        media: "a".into(),
                        from: 60,
                        length: 90,
                        speed,
                        clear_voice: ClearVoice::Normal,
                        ..Item::default()
                    },
                    Item {
                        id: "i2".into(),
                        media: "b".into(),
                        from: 60,
                        length: 90,
                        speed,
                        clear_voice: ClearVoice::Normal,
                        transition: fade,
                        ..Item::default()
                    },
                ],
                ..Timeline::default()
            };
            clear_voice::make_clear_voice(&tl, folder, &stop).unwrap();
            make_sped(&tl, folder, &stop).unwrap();
            let cleared = clear_voice::source_stem("", ClearVoice::Normal);
            let mix = arrangement(&tl, folder, Side::Now, &[]);
            assert!(mix.parts[0].file.to_string_lossy().contains(&cleared), "{:?}", mix.parts[0].file);
            assert!(mix.parts[1].file.to_string_lossy().contains(&cleared), "{:?}", mix.parts[1].file);
            assert_eq!((mix.parts[0].blend_out, mix.parts[1].blend_in), (16 * 1600, 16 * 1600));
            let wins = levels_10ms(&mix, 2740, 50);
            let avg = wins.iter().sum::<f64>() / wins.len() as f64;
            assert!(avg > 0.05, "clear_voice at {times}x crossing is audible (avg={avg:.4})");
            assert!(
                wins.iter().all(|&r| r > avg * 0.6),
                "clear_voice at {times}x has no dropout across crossing: {wins:?}"
            );
        }
    }
}
