//! Redactions on a timeline: spoken-word bleeps in the sound, and face blur in the picture.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use takeworks_media::{BlurBox, BlurMode, Size, detect_face_blurs};
use takeworks_programs::Stop;
use takeworks_sound::{Bleep, PICTURE};
use takeworks_timeline::{BleepStyle, Copy, FaceBlurMode, Item, Kind, Media, Placed, Timeline};

/// Where a clip's picture is kept in the folder of a video.
fn picture_file(folder: &Path, media: &Media) -> PathBuf {
    let clips = folder.join("web/clips");
    match media.kind {
        Kind::Video => clips.join(format!("{}.mp4", media.clip)),
        _ if media.clear => clips.join(format!("{}.png", media.clip)),
        _ => clips.join(format!("{}.jpg", media.clip)),
    }
}

/// The bleeps of the finished sound, in samples of one channel.
///
/// A bleep is kept on its item in pictures of the original file. The item may have been moved, trimmed or sped up
/// since, so each one is mapped through the item's speed back to the pictures of the video. The bleep covers the
/// whole sound there, whatever is heard under it, and never changes the length.
pub(super) fn bleeps(placed: &[Placed], end: u32) -> Vec<Bleep> {
    let mut found = Vec::new();
    for part in placed.iter().filter(|part| part.is_heard() && part.start < end) {
        let moving = part.moving();
        for bleep in part.item.active_bleeps() {
            let first = part.item.speed.played(bleep.start).saturating_sub(part.item.from).min(moving);
            let last = part.item.speed.played(bleep.end).saturating_sub(part.item.from).min(moving);
            let (from, to) = (part.start + first, (part.start + last).min(end));
            if from < to {
                let (start, finish) = (u64::from(from) * PICTURE, u64::from(to) * PICTURE);
                found.push(Bleep { start, end: finish, tone: bleep.style == BleepStyle::Tone });
            }
        }
    }
    found.sort_by_key(|bleep| bleep.start);
    found
}

/// Face blur boxes for every clip or photo that asks for them, in the item's own pictures: 0 is its first one.
///
/// Faces are found on the copied clip or photo, between the item's shown range and the range the blur asks for. The
/// detection is slow, so the boxes are found once before the film is drawn.
pub(super) fn face_blurs(timeline: &Timeline, folder: &Path, stop: &Stop) -> HashMap<String, Vec<BlurBox>> {
    let mut found: HashMap<String, Vec<BlurBox>> = HashMap::new();
    for part in timeline.placed() {
        let Some(blur) = part.item.face_blur.filter(|blur| !blur.mode.is_off()) else { continue };
        if !matches!(part.media.kind, Kind::Video | Kind::Image)
            || part.media.is_scene()
            || part.media.copy != Copy::Ready
            || part.media.width == 0
            || part.media.height == 0
        {
            continue;
        }
        let file = picture_file(folder, &part.media);
        if !file.is_file() {
            continue;
        }
        let is_photo = part.media.kind == Kind::Image;
        let size = Size { width: part.media.width, height: part.media.height };
        let shown = part.item.speed.file(part.item.from)..part.item.speed.file(part.item.from + part.item.length);
        let from = blur.from.unwrap_or(0).max(shown.start);
        let until = blur.until.unwrap_or(u32::MAX).min(shown.end);
        if from >= until {
            continue;
        }
        let mode = match blur.mode {
            FaceBlurMode::All => BlurMode::All,
            FaceBlurMode::Others => BlurMode::Others,
            FaceBlurMode::Off => continue,
        };
        let boxes = match detect_face_blurs(&file, size, is_photo, Some((from, until)), mode, blur.strength, stop) {
            Ok(boxes) => boxes,
            Err(e) => {
                takeworks_video::diagnostic!("face blur on {} skipped: {e}", part.item.id);
                continue;
            }
        };
        let local = local_blurs(&part.item, boxes);
        if !local.is_empty() {
            found.insert(part.item.id.clone(), local);
        }
    }
    found
}

/// Maps face blur boxes found on the file, in its own pictures, to the pictures of the item: 0 is its first shown one.
fn local_blurs(item: &Item, boxes: Vec<BlurBox>) -> Vec<BlurBox> {
    boxes
        .into_iter()
        .filter_map(|box_| {
            let first = item.speed.played(box_.start_frame).saturating_sub(item.from);
            let last = item.speed.played(box_.end_frame).saturating_sub(item.from).min(item.length);
            (first < last).then_some(BlurBox { start_frame: first, end_frame: last, ..box_ })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use takeworks_media::BlurBox;
    use takeworks_timeline::{Command, CutSpan, Item, Media, Speed, Timeline};

    use super::*;

    fn timeline_with_clip() -> (Timeline, String) {
        let mut timeline = Timeline::default();
        let media = timeline.add_media(Media {
            clip: "talk".into(),
            footage: "f-1".into(),
            kind: Kind::Video,
            frames: 300,
            sound: true,
            width: 1080,
            height: 1920,
            ..Media::default()
        });
        timeline
            .apply(&[Command::Add { media, track: None, index: None, start: 0, row: None, new_row: false }], None)
            .unwrap();
        let id = timeline.items[0].id.clone();
        (timeline, id)
    }

    #[test]
    fn a_bleep_follows_its_clip_when_it_is_trimmed_moved_or_sped_up() {
        let (mut timeline, id) = timeline_with_clip();
        timeline
            .apply(
                &[Command::Bleep {
                    ranges: vec![CutSpan::new(30, 60)],
                    style: BleepStyle::Tone,
                    ids: Vec::new(),
                    clear: false,
                }],
                None,
            )
            .unwrap();
        let frames = |timeline: &Timeline| {
            let placed = timeline.placed();
            bleeps(&placed, timeline.frames())
                .into_iter()
                .map(|bleep| (bleep.start / PICTURE, bleep.end / PICTURE, bleep.tone))
                .collect::<Vec<_>>()
        };
        assert_eq!(frames(&timeline), [(30, 60, true)]);

        // trimmed: the bleep stays on the same words of the file
        timeline.apply(&[Command::Trim { id: id.clone(), from: 45, length: 100, start: None }], None).unwrap();
        assert_eq!(frames(&timeline), [(0, 15, true)]);

        // sped up twice: the same words of the file are half as many pictures of the video
        timeline.apply(&[Command::Speed { ids: vec![id.clone()], speed: Speed::of(2.0) }], None).unwrap();
        assert_eq!(frames(&timeline), [(0, 7, true)]);
    }

    #[test]
    fn face_blur_boxes_are_mapped_to_the_item_pictures() {
        let item = Item { from: 60, length: 120, speed: Speed::of(2.0), ..Item::default() };
        let boxes = vec![BlurBox { start_frame: 80, end_frame: 200, x: 0, y: 0, width: 10, height: 10, strength: 0.6 }];
        let local = local_blurs(&item, boxes);
        // played frames of file 80..200 at 2x are 40..100, minus the item's from (60) => 0..40, clamped to 120
        assert_eq!(local.len(), 1);
        assert_eq!((local[0].start_frame, local[0].end_frame), (0, 40));

        let item = Item { from: 0, length: 90, speed: Speed::USUAL, ..Item::default() };
        let boxes = vec![
            BlurBox { start_frame: 10, end_frame: 40, x: 0, y: 0, width: 10, height: 10, strength: 0.6 },
            BlurBox { start_frame: 200, end_frame: 220, x: 0, y: 0, width: 10, height: 10, strength: 0.6 },
        ];
        let local = local_blurs(&item, boxes);
        assert_eq!(local.len(), 1, "a box past the end of the item is left out");
        assert_eq!((local[0].start_frame, local[0].end_frame), (10, 40));
    }
}
