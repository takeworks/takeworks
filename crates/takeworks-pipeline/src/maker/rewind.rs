//! Rewind fill-in skill helpers: chronological auto-chaptering, contact sheets for agent vision,
//! hero-resolution media preparation, and cover thumbnail generation for fill-in videos.

use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use image::{GenericImage, Rgb, RgbImage, imageops::FilterType};
use serde_json::{Map, Value, json};
use takeworks_library::{Footage, FootageKind, Library, VideoRef, probe};
use takeworks_media::{Dress, Shot, Size};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_video::{Clip, Frame, Scene};

use super::hand_export::COVER;
use crate::{Error, Result};

/// Maximum side for Rewind hero photos (never enlarges smaller photos past their native size).
const HERO_PHOTO_MAX: u32 = 1920;
/// Maximum side for Rewind hero video clips (never enlarges smaller clips).
const HERO_VIDEO_MAX: u32 = 1080;
/// Longest prepared duration per Rewind video clip.
const HERO_VIDEO_SECONDS: f64 = 6.0;
/// Frame rate of fill-in pages.
const FPS: u32 = 30;
/// Maximum candidate files shown to the agent in contact sheets.
pub(super) const MAX_AGENT_FILES: usize = 32;

/// One validated chapter ready for media preparation.
#[derive(Debug, Clone)]
pub(super) struct ChapterSpec {
    pub heading: String,
    pub files: Vec<Footage>,
}

/// Draws `soi/cover.jpg` for any fill-in video (Memory wall or Rewind) using the same cover file
/// name and helper as hand-edited timeline videos (`hand_export::COVER`).
pub(super) fn draw_fill_in_cover(source: &Path, folder: &Path, frame: Frame, stop: &Stop) -> Result<()> {
    if !source.is_file() {
        return Ok(());
    }
    let pictures = folder.join("shots");
    fs::create_dir_all(&pictures)?;
    let size = Size { width: (frame.width / 2).max(2), height: (frame.height / 2).max(2) };
    let shot = Shot {
        file: source.to_path_buf(),
        from: 0,
        speed: 100,
        length: 1,
        until: None,
        since: 0,
        change: None,
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        blurs: Vec::new(),
    };
    shot.draw_first(size, (&[], 0), &pictures.join(COVER), stop)?;
    Ok(())
}

/// Sorts photos and video clips by `Footage.taken` ascending, with undated files placed last
/// in alphabetical order of their file name.
pub(super) fn sort_chronological(files: &mut [Footage]) {
    files.sort_by_cached_key(|file| {
        let taken = file.taken.as_deref().unwrap_or_default();
        (taken.is_empty(), taken.to_owned(), file.name.to_lowercase(), file.id.clone())
    });
}

/// Parses `(year, month, day)` from `Footage.taken` (`YYYY-MM-DD` or `YYYY-MM-DD HH:MM`).
fn parse_ymd(taken: &str) -> Option<(u32, u32, u32)> {
    let date = taken.split_whitespace().next()?;
    let mut parts = date.split('-');
    let y = parts.next()?.parse::<u32>().ok()?;
    let m = parts.next()?.parse::<u32>().ok()?;
    let d = parts.next()?.parse::<u32>().ok()?;
    (y > 1980 && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m, d))
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Moments",
    }
}

fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Part",
    }
}

fn season_key(year: u32, month: u32) -> (u32, u8, &'static str) {
    match month {
        1..=2 => (year, 0, "Winter"),
        3..=5 => (year, 1, "Spring"),
        6..=8 => (year, 2, "Summer"),
        9..=11 => (year, 3, "Autumn"),
        12 => (year, 4, "December"),
        _ => (year, 5, "Year"),
    }
}

/// Spread-samples up to `limit` items while keeping the first, last, and chronological order.
fn sample_evenly<T: Clone>(items: &[T], limit: usize) -> Vec<T> {
    if items.len() <= limit || limit == 0 {
        return items.to_vec();
    }
    if limit == 1 {
        return vec![items[0].clone()];
    }
    let last = items.len() - 1;
    (0..limit).map(|i| items[i * last / (limit - 1)].clone()).collect()
}

#[derive(Debug, Clone)]
struct Bucket {
    heading: String,
    items: Vec<Footage>,
    first_ym: Option<(u32, u32)>,
    last_ym: Option<(u32, u32)>,
}

/// Builds 4 to 8 chronological chapters (2 to 4 unique files each) from dates (`Footage.taken`).
/// Undated files go last in filename order, using neutral `"Part N"` headings that invent nothing.
pub(super) fn auto_chapters(sorted_files: &[Footage]) -> Vec<Value> {
    let mut files = sorted_files.to_vec();
    sort_chronological(&mut files);
    if files.len() < 4 {
        return Vec::new();
    }

    let mut dated: Vec<(Footage, (u32, u32, u32))> = Vec::new();
    let mut undated: Vec<Footage> = Vec::new();
    for file in files {
        if let Some(ymd) = file.taken.as_deref().and_then(parse_ymd) {
            dated.push((file, ymd));
        } else {
            undated.push(file);
        }
    }

    let mut buckets = if dated.is_empty() { split_undated(&undated) } else { build_dated_buckets(&dated, &undated) };

    // Merge any single-file bucket into its nearest chronological neighbor so every chapter has >= 2 files.
    while buckets.len() > 1 {
        let Some(idx) = buckets.iter().position(|b| b.items.len() < 2) else { break };
        let orphan = buckets.remove(idx);
        let target_idx = if idx < buckets.len() { idx } else { idx - 1 };
        let multi_year = spans_multiple_years(&dated);
        if idx < buckets.len() {
            let mut combined = orphan.items;
            combined.append(&mut buckets[target_idx].items);
            buckets[target_idx].items = combined;
            let first = orphan.first_ym.or(buckets[target_idx].first_ym);
            let last = buckets[target_idx].last_ym.or(orphan.last_ym);
            buckets[target_idx].first_ym = first;
            buckets[target_idx].last_ym = last;
            if let (Some(a), Some(b)) = (first, last) {
                buckets[target_idx].heading = span_heading(a, b, multi_year);
            }
        } else {
            buckets[target_idx].items.extend(orphan.items);
            let first = buckets[target_idx].first_ym.or(orphan.first_ym);
            let last = orphan.last_ym.or(buckets[target_idx].last_ym);
            buckets[target_idx].first_ym = first;
            buckets[target_idx].last_ym = last;
            if let (Some(a), Some(b)) = (first, last) {
                buckets[target_idx].heading = span_heading(a, b, multi_year);
            }
        }
    }

    // If too many chapters (> 8), merge the smallest adjacent pair until <= 8.
    let multi_year = spans_multiple_years(&dated);
    while buckets.len() > 8 {
        let mut best_i = 0;
        let mut best_sum = usize::MAX;
        for i in 0..(buckets.len() - 1) {
            let sum = buckets[i].items.len() + buckets[i + 1].items.len();
            if sum < best_sum {
                best_sum = sum;
                best_i = i;
            }
        }
        let right = buckets.remove(best_i + 1);
        buckets[best_i].items.extend(right.items);
        buckets[best_i].last_ym = right.last_ym.or(buckets[best_i].last_ym);
        if let (Some(a), Some(b)) = (buckets[best_i].first_ym, buckets[best_i].last_ym) {
            buckets[best_i].heading = span_heading(a, b, multi_year);
        }
    }

    // If fewer than 4 chapters and enough files exist (>= 8), split the largest chapter chronologically.
    while buckets.len() < 4 {
        let Some((idx, _)) =
            buckets.iter().enumerate().filter(|(_, b)| b.items.len() >= 4).max_by_key(|(_, b)| b.items.len())
        else {
            break;
        };
        let split_at = buckets[idx].items.len() / 2;
        let second_items = buckets[idx].items.split_off(split_at);
        let base_heading = buckets[idx].heading.clone();
        let (h1, h2) = split_headings(&base_heading, &buckets[idx].items, &second_items);
        buckets[idx].heading = h1;
        buckets.insert(
            idx + 1,
            Bucket { heading: h2, items: second_items, first_ym: buckets[idx].first_ym, last_ym: buckets[idx].last_ym },
        );
    }

    // Cap each chapter to 4 unique files (spread evenly across the bucket) and emit JSON.
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for bucket in buckets {
        let unique: Vec<Footage> = bucket.items.into_iter().filter(|f| seen.insert(f.id.clone())).collect();
        if unique.len() < 2 {
            continue;
        }
        let chosen = sample_evenly(&unique, 4);
        let ids: Vec<Value> = chosen.into_iter().map(|f| Value::String(f.id)).collect();
        out.push(json!({
            "heading": bucket.heading,
            "files": ids
        }));
    }
    out
}

fn spans_multiple_years(dated: &[(Footage, (u32, u32, u32))]) -> bool {
    let Some((_, (first_y, _, _))) = dated.first() else { return false };
    dated.iter().any(|(_, (y, _, _))| y != first_y)
}

fn span_heading(a: (u32, u32), b: (u32, u32), multi_year: bool) -> String {
    if a == b {
        if multi_year { format!("{} {}", month_short(a.1), a.0) } else { month_name(a.1).to_owned() }
    } else if a.0 == b.0 {
        if multi_year {
            format!("{}–{} {}", month_short(a.1), month_short(b.1), a.0)
        } else {
            format!("{} – {}", month_short(a.1), month_short(b.1))
        }
    } else {
        format!("{} {} – {} {}", month_short(a.1), a.0, month_short(b.1), b.0)
    }
}

fn split_headings(base: &str, first: &[Footage], second: &[Footage]) -> (String, String) {
    let first_day = first.first().and_then(|f| f.taken.as_deref()).and_then(parse_ymd);
    let first_end = first.last().and_then(|f| f.taken.as_deref()).and_then(parse_ymd);
    let second_day = second.first().and_then(|f| f.taken.as_deref()).and_then(parse_ymd);
    let second_end = second.last().and_then(|f| f.taken.as_deref()).and_then(parse_ymd);
    if let (Some((_, m1, d1)), Some((_, _, d1e)), Some((_, m2, d2)), Some((_, _, d2e))) =
        (first_day, first_end, second_day, second_end)
        && (m1 != m2 || d1e < d2)
    {
        let h1 =
            if d1 == d1e { format!("{} {d1}", month_short(m1)) } else { format!("{} {d1}–{d1e}", month_short(m1)) };
        let h2 =
            if d2 == d2e { format!("{} {d2}", month_short(m2)) } else { format!("{} {d2}–{d2e}", month_short(m2)) };
        return (h1, h2);
    }
    if base.starts_with("Early ") || base.starts_with("Late ") || base.ends_with(" I") || base.ends_with(" II") {
        (format!("{base} A"), format!("{base} B"))
    } else {
        (format!("Early {base}"), format!("Late {base}"))
    }
}

fn split_undated(undated: &[Footage]) -> Vec<Bucket> {
    let total = undated.len();
    let max_chapters = (total / 2).clamp(1, 8);
    let desired = ((total as f64) / 3.5).ceil() as usize;
    let count = desired.clamp(4.min(max_chapters), max_chapters);
    let mut buckets = Vec::with_capacity(count);
    for i in 0..count {
        let start = i * total / count;
        let end = (i + 1) * total / count;
        buckets.push(Bucket {
            heading: format!("Part {}", i + 1),
            items: undated[start..end].to_vec(),
            first_ym: None,
            last_ym: None,
        });
    }
    buckets
}

fn build_dated_buckets(dated: &[(Footage, (u32, u32, u32))], undated: &[Footage]) -> Vec<Bucket> {
    let multi_year = spans_multiple_years(dated);
    let mut by_month: Vec<Bucket> = Vec::new();
    for (file, (y, m, _)) in dated {
        let ym = (*y, *m);
        if let Some(last) = by_month.last_mut().filter(|b| b.last_ym == Some(ym)) {
            last.items.push(file.clone());
        } else {
            by_month.push(Bucket {
                heading: span_heading(ym, ym, multi_year),
                items: vec![file.clone()],
                first_ym: Some(ym),
                last_ym: Some(ym),
            });
        }
    }

    // When a full year has > 8 distinct months, group by seasons instead so chapters stay crisp.
    let mut buckets = if by_month.len() > 8 {
        let mut by_season: Vec<((u32, u8), Bucket)> = Vec::new();
        for (file, (y, m, _)) in dated {
            let (sy, sk, label) = season_key(*y, *m);
            let key = (sy, sk);
            if let Some((_, last)) = by_season.last_mut().filter(|(k, _)| *k == key) {
                last.items.push(file.clone());
                last.last_ym = Some((*y, *m));
            } else {
                let heading = if multi_year { format!("{label} {sy}") } else { label.to_owned() };
                by_season.push((
                    key,
                    Bucket { heading, items: vec![file.clone()], first_ym: Some((*y, *m)), last_ym: Some((*y, *m)) },
                ));
            }
        }
        by_season.into_iter().map(|(_, b)| b).collect()
    } else {
        by_month
    };

    // Undated files always go last in alphabetical filename order.
    if !undated.is_empty() {
        let mut rest = undated.to_vec();
        sort_chronological(&mut rest);
        buckets.push(Bucket { heading: "More moments".into(), items: rest, first_ym: None, last_ym: None });
    }
    buckets
}

/// Resolves validated chapter objects (`[{ heading, files: [id...] }]`) into real [`Footage`] entries.
pub(super) fn resolve_chapters(
    library: &Library,
    scope: VideoRef<'_>,
    chapters_val: Option<&Value>,
) -> Result<Vec<ChapterSpec>> {
    let Some(items) = chapters_val.and_then(Value::as_array) else { return Ok(Vec::new()) };
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let all = library.footage_for(scope)?;
    let resolve_one = |needle: &str| -> Option<Footage> {
        let trimmed = needle.trim();
        let low = trimmed.to_lowercase();
        all.iter()
            .find(|f| {
                matches!(f.kind, FootageKind::Image | FootageKind::Video)
                    && (f.id == trimmed || f.name.to_lowercase() == low || f.file.to_lowercase() == low)
            })
            .cloned()
    };

    let mut seen = HashSet::new();
    let mut chapters = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        let Some(map) = item.as_object() else { continue };
        let heading = map
            .get("heading")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Moments")
            .to_owned();
        let raw_files: &[Value] = match map.get("files") {
            Some(Value::Array(arr)) => arr.as_slice(),
            Some(Value::Object(obj)) => obj.get("files").and_then(Value::as_array).map_or(&[], Vec::as_slice),
            _ => &[],
        };
        let mut files = Vec::new();
        for entry in raw_files {
            let key =
                entry.as_str().or_else(|| entry.as_object().and_then(|m| m.get("id")?.as_str())).unwrap_or_default();
            let Some(found) = resolve_one(key) else {
                return Err(Error::Step(format!("Chapter #{}: file \"{key}\" was not found", idx + 1)));
            };
            if !seen.insert(found.id.clone()) {
                return Err(Error::Step(format!(
                    "Chapter #{}: \"{}\" is already used in another chapter",
                    idx + 1,
                    found.name
                )));
            }
            files.push(found);
        }
        if files.len() < 2 {
            return Err(Error::Step(format!("Chapter #{}: needs at least 2 photos or clips", idx + 1)));
        }
        chapters.push(ChapterSpec { heading, files });
    }
    Ok(chapters)
}

struct PreparedHero {
    chapter: usize,
    item: Value,
    clip: Clip,
    cover_file: PathBuf,
}

/// Prepares hero-resolution photos and clips for Rewind chapters (never enlarging past native size).
/// Returns `(chapters_json, all_clips, cover_source_path)`.
pub(super) fn prepare_rewind_media(
    library: &Library,
    chapters: &[ChapterSpec],
    web: &Path,
    stop: &Stop,
) -> Result<(Vec<Value>, Vec<Clip>, Option<PathBuf>)> {
    let clips_dir = web.join("clips");
    fs::create_dir_all(&clips_dir)?;

    let mut flat: Vec<(usize, Footage, PathBuf)> = Vec::new();
    for (ci, ch) in chapters.iter().enumerate() {
        for file in &ch.files {
            flat.push((ci, file.clone(), library.footage_file(file)));
        }
    }

    let mut prepared: Vec<Option<PreparedHero>> = Vec::with_capacity(flat.len());
    prepared.resize_with(flat.len(), || None);
    for (chunk_idx, chunk) in flat.chunks(3).enumerate() {
        stop.check()?;
        let base = chunk_idx * 3;
        let results: Vec<Result<Option<PreparedHero>>> = thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .enumerate()
                .map(|(offset, (ci, footage, source))| {
                    let seq = base + offset;
                    let clips_dir = clips_dir.as_path();
                    scope.spawn(move || prepare_one_hero(seq, *ci, footage, source, clips_dir, stop))
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err(Error::Io(io::Error::other("rewind media prep failed")))))
                .collect()
        });
        for (offset, item) in results.into_iter().enumerate() {
            prepared[base + offset] = item?;
        }
    }

    let mut per_chapter: Vec<Vec<Value>> = vec![Vec::new(); chapters.len()];
    let mut all_clips = Vec::new();
    let mut cover_source = None;
    for entry in prepared.into_iter().flatten() {
        if cover_source.is_none() {
            cover_source = Some(entry.cover_file);
        }
        per_chapter[entry.chapter].push(entry.item);
        all_clips.push(entry.clip);
    }

    let mut chapters_json = Vec::new();
    for (ci, ch) in chapters.iter().enumerate() {
        if per_chapter[ci].is_empty() {
            continue;
        }
        chapters_json.push(json!({
            "heading": ch.heading,
            "items": per_chapter[ci]
        }));
    }
    Ok((chapters_json, all_clips, cover_source))
}

fn prepare_one_hero(
    seq: usize,
    chapter: usize,
    footage: &Footage,
    source: &Path,
    clips_dir: &Path,
    stop: &Stop,
) -> Result<Option<PreparedHero>> {
    stop.check()?;
    if !source.is_file() {
        return Ok(None);
    }
    if footage.kind == FootageKind::Image {
        let name = format!("rw-p{seq:02}");
        let target = clips_dir.join(format!("{name}.jpg"));
        let scale =
            format!("scale='min({HERO_PHOTO_MAX},iw)':'min({HERO_PHOTO_MAX},ih)':force_original_aspect_ratio=decrease");
        let words = arguments![
            "-i",
            source,
            "-frames:v",
            "1",
            "-vf",
            scale,
            "-map_metadata",
            "-1",
            "-q:v",
            "2",
            "-update",
            "1",
            &target
        ];
        let ok = match Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop) {
            Ok(_) => true,
            Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
            Err(_) => {
                let words =
                    arguments!["-s", "format", "jpeg", "-Z", HERO_PHOTO_MAX.to_string(), source, "--out", &target];
                match Run::new("sips", words).patience(Duration::from_secs(60)).wait(stop) {
                    Ok(_) => true,
                    Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
                    Err(_) => false,
                }
            }
        };
        if !ok || !target.is_file() {
            return Ok(None);
        }
        let info = probe(&target);
        let (width, height) = info.size.unzip();
        let clip = Clip {
            clip: name.clone(),
            kind: FootageKind::Image,
            id: footage.id.clone(),
            name: footage.name.clone(),
            credit: footage.credit.clone(),
            folder: footage.folder.clone(),
            width,
            height,
            ..Clip::default()
        };
        let item = json!({
            "id": footage.id,
            "kind": "image",
            "src": format!("clips/{name}.jpg"),
            "width": width.unwrap_or(900),
            "height": height.unwrap_or(1200)
        });
        return Ok(Some(PreparedHero { chapter, item, clip, cover_file: target }));
    }

    let name = format!("rw-v{seq:02}");
    let target = clips_dir.join(format!("{name}.mp4"));
    let total = footage.seconds.unwrap_or(HERO_VIDEO_SECONDS).max(0.5);
    let dur = total.min(HERO_VIDEO_SECONDS);
    let start = if total > dur + 2.0 { (total - dur) * 0.15 } else { 0.0 };
    let vf = format!(
        "scale='if(gt(iw,ih),min({HERO_VIDEO_MAX},iw),-2)':'if(gt(iw,ih),-2,min({HERO_VIDEO_MAX},ih))',fps={FPS},format=yuv420p,setsar=1"
    );
    let words = arguments![
        "-ss",
        format!("{start:.3}"),
        "-t",
        format!("{dur:.3}"),
        "-i",
        source,
        "-map",
        "0:v:0",
        "-an",
        "-map_metadata",
        "-1",
        "-vf",
        vf,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "19",
        "-g",
        "15",
        "-movflags",
        "+faststart",
        &target
    ];
    match Run::ffmpeg(words).patience(Duration::from_secs(180)).wait(stop) {
        Ok(_) => {}
        Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
        Err(_) => return Ok(None),
    }
    if !fs::metadata(&target).is_ok_and(|m| m.len() >= 1000) {
        return Ok(None);
    }
    let poster = clips_dir.join(format!("{name}-poster.jpg"));
    let _ = Run::ffmpeg(arguments!["-i", &target, "-frames:v", "1", "-q:v", "3", "-update", "1", &poster])
        .patience(Duration::from_secs(30))
        .wait(stop);
    let info = probe(&target);
    let (width, height) = info.size.unzip();
    let actual = if info.seconds > 0.1 { info.seconds } else { dur };
    let frames = (actual * f64::from(FPS)).round().max(1.0) as u32;
    let clip = Clip {
        clip: name.clone(),
        kind: FootageKind::Video,
        id: footage.id.clone(),
        name: footage.name.clone(),
        credit: footage.credit.clone(),
        folder: footage.folder.clone(),
        from: Some(start),
        sound: Some(false),
        seconds: Some(actual),
        width,
        height,
    };
    let item = json!({
        "id": footage.id,
        "kind": "video",
        "src": format!("clips/{name}.mp4"),
        "poster": format!("clips/{name}-poster.jpg"),
        "frames_dir": format!("clips/{name}"),
        "frames": frames,
        "seconds": actual,
        "width": width.unwrap_or(1080),
        "height": height.unwrap_or(1920)
    });
    let cover_file = if poster.is_file() { poster } else { target };
    Ok(Some(PreparedHero { chapter, item, clip, cover_file }))
}

/// Builds scene markers matching `skills/rewind/page.html`'s timing budget (Opening, Chapters, Ending).
pub(super) fn rewind_scenes(chapters: &[ChapterSpec], duration: f64) -> Vec<Scene> {
    let open_dur = (duration * 0.11).clamp(2.8, 4.0);
    let end_dur = (duration * 0.14).clamp(3.8, 5.2);
    let chap_total = (duration - open_dur - end_dur).max(4.0);
    let total_items: usize = chapters.iter().map(|c| c.files.len().max(1)).sum::<usize>().max(1);

    let mut scenes = vec![Scene { name: "Opening".into(), a: 0.0, b: open_dur, ..Scene::default() }];
    let mut cursor = open_dur;
    for ch in chapters {
        let share = chap_total * (ch.files.len().max(1) as f64) / (total_items as f64);
        scenes.push(Scene { name: ch.heading.clone(), a: cursor, b: cursor + share, ..Scene::default() });
        cursor += share;
    }
    scenes.push(Scene { name: "Ending".into(), a: cursor, b: duration, ..Scene::default() });
    scenes
}

/// Builds labelled 4x4 contact sheet(s) in `out_dir` so an agent can inspect every photo and video clip
/// in 1–2 file reads without leaving the read-only folder.
pub(super) fn build_contact_sheets(
    library: &Library,
    files: &[Footage],
    out_dir: &Path,
    stop: &Stop,
) -> Result<Vec<String>> {
    fs::create_dir_all(out_dir)?;
    const CELL: u32 = 280;
    const GAP: u32 = 8;
    const COLS: u32 = 4;
    const PER_SHEET: usize = 16;

    let mut names = Vec::new();
    for (sheet_idx, chunk) in files.chunks(PER_SHEET).enumerate() {
        stop.check()?;
        let rows = (chunk.len() as u32).div_ceil(COLS).max(1);
        let width = COLS * CELL + (COLS + 1) * GAP;
        let height = rows * CELL + (rows + 1) * GAP;
        let mut canvas = RgbImage::from_pixel(width, height, Rgb([27, 26, 24]));

        for (offset, footage) in chunk.iter().enumerate() {
            stop.check()?;
            let number = sheet_idx * PER_SHEET + offset + 1;
            let col = (offset as u32) % COLS;
            let row = (offset as u32) / COLS;
            let x0 = GAP + col * (CELL + GAP);
            let y0 = GAP + row * (CELL + GAP);
            let source = library.footage_file(footage);
            if let Some(thumb) = load_cell_thumb(&source, footage, CELL, out_dir, number, stop) {
                let _ = canvas.copy_from(&thumb, x0, y0);
            }
            draw_index_badge(&mut canvas, x0 + 6, y0 + 6, number);
        }

        let name = format!("sheet-{}.jpg", sheet_idx + 1);
        let path = out_dir.join(&name);
        canvas.save(&path).map_err(|e| Error::Io(io::Error::other(e)))?;
        names.push(name);
    }
    Ok(names)
}

fn load_cell_thumb(
    source: &Path,
    footage: &Footage,
    cell: u32,
    tmp_dir: &Path,
    number: usize,
    stop: &Stop,
) -> Option<RgbImage> {
    if !source.is_file() {
        return None;
    }
    let img = if footage.kind == FootageKind::Video {
        let frame_path = tmp_dir.join(format!(".tmp-frame-{number}.jpg"));
        let seek = footage.seconds.map_or(0.5, |s| (s * 0.25).min(3.0));
        let words = arguments![
            "-ss",
            format!("{seek:.2}"),
            "-i",
            source,
            "-frames:v",
            "1",
            "-q:v",
            "5",
            "-update",
            "1",
            &frame_path
        ];
        let _ = Run::ffmpeg(words).patience(Duration::from_secs(30)).wait(stop);
        let opened = image::open(&frame_path).ok();
        let _ = fs::remove_file(&frame_path);
        opened
    } else {
        image::open(source).ok().or_else(|| {
            let tmp = tmp_dir.join(format!(".tmp-img-{number}.jpg"));
            let words = arguments!["-i", source, "-frames:v", "1", "-q:v", "5", "-update", "1", &tmp];
            let _ = Run::ffmpeg(words).patience(Duration::from_secs(30)).wait(stop);
            let opened = image::open(&tmp).ok();
            let _ = fs::remove_file(&tmp);
            opened
        })
    }?;
    Some(img.resize_to_fill(cell, cell, FilterType::Triangle).to_rgb8())
}

/// Draws a crisp high-contrast black badge with white bitmap digits (`1..99`) at `(x, y)`.
fn draw_index_badge(img: &mut RgbImage, x: u32, y: u32, number: usize) {
    let text = number.to_string();
    let scale: u32 = 3;
    let pad: u32 = 6;
    let char_w = 5 * scale;
    let char_h = 7 * scale;
    let gap = scale;
    let box_w = pad * 2 + (text.len() as u32) * char_w + (text.len().saturating_sub(1) as u32) * gap;
    let box_h = pad * 2 + char_h;

    for dy in 0..box_h {
        for dx in 0..box_w {
            let px = x + dx;
            let py = y + dy;
            if px < img.width() && py < img.height() {
                let border = dx == 0 || dy == 0 || dx + 1 == box_w || dy + 1 == box_h;
                let color = if border { Rgb([246, 241, 231]) } else { Rgb([27, 26, 24]) };
                img.put_pixel(px, py, color);
            }
        }
    }

    for (idx, ch) in text.chars().enumerate() {
        let glyph = digit_bitmap(ch);
        let gx = x + pad + (idx as u32) * (char_w + gap);
        let gy = y + pad;
        for (row, bits) in glyph.iter().enumerate() {
            for col in 0..5u32 {
                if (bits >> (4 - col)) & 1 == 1 {
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let px = gx + col * scale + sx;
                            let py = gy + (row as u32) * scale + sy;
                            if px < img.width() && py < img.height() {
                                img.put_pixel(px, py, Rgb([255, 255, 255]));
                            }
                        }
                    }
                }
            }
        }
    }
}

const fn digit_bitmap(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        _ => [0; 7],
    }
}

/// Normalizes agent-returned Rewind JSON values: ensures `folder` has the right shape
/// (`{"folder": "..."}` or array of ids) and deduplicates any accidentally repeated file id across chapters.
pub(super) fn normalize_agent_rewind(raw: &mut Map<String, Value>, fallback_folder: Option<&Value>) {
    let needs_folder_fix = match raw.get("folder") {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                true
            } else {
                raw.insert("folder".into(), json!({ "folder": trimmed }));
                false
            }
        }
        Some(Value::Object(obj)) => {
            let has_valid = obj.get("folder").and_then(Value::as_str).is_some_and(|s| !s.trim().is_empty())
                || obj.get("files").and_then(Value::as_array).is_some_and(|a| !a.is_empty());
            if !has_valid {
                if let Some(id) = obj.get("id").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    raw.insert("folder".into(), json!({ "folder": id }));
                    false
                } else {
                    true
                }
            } else {
                false
            }
        }
        _ => false,
    };
    if needs_folder_fix && let Some(folder) = fallback_folder {
        raw.insert("folder".into(), folder.clone());
    }
    if let Some(chapters) = raw.get_mut("chapters").and_then(Value::as_array_mut) {
        let mut seen = HashSet::new();
        chapters.retain_mut(|ch| {
            let Some(map) = ch.as_object_mut() else { return false };
            if let Some(files) = map.get_mut("files").and_then(Value::as_array_mut) {
                files.retain(|entry| {
                    let id = entry
                        .as_str()
                        .or_else(|| entry.as_object().and_then(|m| m.get("id")?.as_str()))
                        .unwrap_or_default()
                        .trim()
                        .to_owned();
                    !id.is_empty() && seen.insert(id)
                });
                if files.len() > 4 {
                    files.truncate(4);
                }
                files.len() >= 2
            } else {
                false
            }
        });
        if chapters.len() > 8 {
            chapters.truncate(8);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_file(id: &str, name: &str, kind: FootageKind, taken: Option<&str>) -> Footage {
        Footage {
            id: id.into(),
            name: name.into(),
            kind,
            scope: "all".into(),
            file: name.into(),
            size: 1024,
            added: 0.0,
            credit: String::new(),
            source: String::new(),
            folder: String::new(),
            seconds: None,
            sound: None,
            width: Some(900),
            height: Some(1200),
            taken: taken.map(str::to_owned),
        }
    }

    #[test]
    fn sorts_dated_first_and_undated_last_by_name() {
        let mut files = vec![
            fake_file("u2", "IMG_9000.jpg", FootageKind::Image, None),
            fake_file("d2", "clip.mp4", FootageKind::Video, Some("2026-07-04 10:00")),
            fake_file("u1", "IMG_1000.jpg", FootageKind::Image, None),
            fake_file("d1", "first.jpg", FootageKind::Image, Some("2026-02-14 08:00")),
        ];
        sort_chronological(&mut files);
        let ids: Vec<&str> = files.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, vec!["d1", "d2", "u1", "u2"]);
    }

    #[test]
    fn auto_chapters_groups_by_months_and_puts_undated_last() {
        let files = vec![
            fake_file("1", "a.jpg", FootageKind::Image, Some("2026-02-01")),
            fake_file("2", "b.jpg", FootageKind::Image, Some("2026-02-15")),
            fake_file("3", "c.mp4", FootageKind::Video, Some("2026-04-03")),
            fake_file("4", "d.jpg", FootageKind::Image, Some("2026-04-20")),
            fake_file("5", "e.jpg", FootageKind::Image, Some("2026-07-10")),
            fake_file("6", "f.jpg", FootageKind::Image, Some("2026-07-11")),
            fake_file("7", "g.jpg", FootageKind::Image, Some("2026-10-05")),
            fake_file("8", "h.jpg", FootageKind::Image, Some("2026-10-19")),
            fake_file("9", "z_extra1.jpg", FootageKind::Image, None),
            fake_file("10", "z_extra2.jpg", FootageKind::Image, None),
        ];
        let chapters = auto_chapters(&files);
        assert_eq!(chapters.len(), 5);
        assert_eq!(chapters[0]["heading"], "February");
        assert_eq!(chapters[1]["heading"], "April");
        assert_eq!(chapters[2]["heading"], "July");
        assert_eq!(chapters[3]["heading"], "October");
        assert_eq!(chapters[4]["heading"], "More moments");
        assert_eq!(chapters[4]["files"], json!(["9", "10"]));
    }

    #[test]
    fn auto_chapters_groups_12_months_into_seasons() {
        let mut files = Vec::new();
        for m in 1..=12 {
            files.push(fake_file(
                &format!("a{m}"),
                &format!("a{m}.jpg"),
                FootageKind::Image,
                Some(&format!("2026-{m:02}-05")),
            ));
            files.push(fake_file(
                &format!("b{m}"),
                &format!("b{m}.jpg"),
                FootageKind::Image,
                Some(&format!("2026-{m:02}-20")),
            ));
        }
        let chapters = auto_chapters(&files);
        assert!((4..=8).contains(&chapters.len()));
        assert_eq!(chapters[0]["heading"], "Winter");
        assert_eq!(chapters[1]["heading"], "Spring");
        assert_eq!(chapters[2]["heading"], "Summer");
        assert_eq!(chapters[3]["heading"], "Autumn");
        for ch in &chapters {
            let n = ch["files"].as_array().unwrap().len();
            assert!((2..=4).contains(&n));
        }
    }

    #[test]
    fn auto_chapters_handles_22_undated_files_without_inventing_dates() {
        let files: Vec<Footage> = (1..=22)
            .map(|i| fake_file(&format!("f{i:02}"), &format!("IMG_{i:04}.jpg"), FootageKind::Image, None))
            .collect();
        let chapters = auto_chapters(&files);
        assert!((4..=8).contains(&chapters.len()));
        let mut seen = HashSet::new();
        for (idx, ch) in chapters.iter().enumerate() {
            assert_eq!(ch["heading"], format!("Part {}", idx + 1));
            let arr = ch["files"].as_array().unwrap();
            assert!((2..=4).contains(&arr.len()));
            for id in arr {
                assert!(seen.insert(id.as_str().unwrap().to_owned()));
            }
        }
    }
}
