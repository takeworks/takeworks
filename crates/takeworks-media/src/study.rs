//! Looks at somebody's video to learn how it is made: how often it cuts, what its shots look like and
//! how things move.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
    thread,
    time::Duration,
};

use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops, imageops::FilterType};
use regex::Regex;
use takeworks_library::probe;
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};

use crate::{Error, Result, digits};

/// Seconds. Of a video longer than `LONG`, only the first `LEARNED_PART` are studied.
const LONG: f64 = 180.0;
const LEARNED_PART: f64 = 90.0;
/// Pictures of shots, and of one shot in motion.
const MOMENTS: usize = 12;
const FEWEST_MOMENTS: usize = 4;
const MOTION_PER_SECOND: f64 = 6.0;
/// The change between two frames that is surely a cut in filmed footage.
const HARD_CUT: f64 = 0.28;
/// The smallest change that may be one in an animation.
const SOFT_CUT: f64 = 0.05;

/// The width of a picture on a sheet, the space next to it, and the space for its time above it.
const CELL: u32 = 360;
const GAP: u32 = 8;
const LABEL: u32 = 32;
const IN_A_ROW: u32 = 4;

/// What was measured. The pictures lie in the folder given to [`study`].
#[derive(Debug, Clone, PartialEq)]
pub struct Study {
    /// Width and height in pixels, as shown.
    pub size: (u32, u32),
    /// Length of the whole video in seconds.
    pub duration: f64,
    /// How many seconds of it were studied.
    pub studied: f64,
    /// How many shots these have.
    pub shots: usize,
    /// The usual length of a shot in seconds.
    pub pace: f64,
    /// A picture of each of twelve moments, in order.
    pub frames: Vec<PathBuf>,
}

/// Measures a video. `known_duration`: its length, when `source` is only the start of it.
///
/// Writes `shots.jpg`, with a picture of twelve moments, and `motion.jpg`, with two seconds in a row.
pub fn study(source: &Path, known_duration: Option<f64>, folder: &Path, stop: &Stop) -> Result<Study> {
    let about = probe(source);
    let size = about.size.filter(|_| about.seconds > 0.0).ok_or(Error::NoPicture)?;
    let known = known_duration.filter(|seconds| *seconds > 0.0);
    let most = if known.unwrap_or(about.seconds) > LONG { LEARNED_PART } else { LONG };
    let studied = round(about.seconds.min(most), 10.0);

    let cuts = cuts(&changes(source, studied, stop)?, studied);
    let lengths = lengths(&cuts, studied);
    let take = |times: Vec<f64>, name: &str, width: u32| {
        let latest = (about.seconds - 0.08).max(0.0);
        let wanted = times.into_iter().enumerate();
        let wanted = wanted.map(|(i, time)| (time, time.clamp(0.0, latest), folder.join(format!("{name}{i:02}.jpg"))));
        grab(source, wanted.collect(), width, stop)
    };
    let shots = take(moments(&cuts, studied), "shot-", 540)?;
    if shots.len() < FEWEST_MOMENTS {
        return Err(Error::NoPicture);
    }
    let motion = take(motion(&cuts, &lengths), "motion-", CELL)?;
    write_sheet(&shots, &folder.join("shots.jpg"))?;
    write_sheet(if motion.is_empty() { &shots } else { &motion }, &folder.join("motion.jpg"))?;
    Ok(Study {
        size,
        duration: round(known.unwrap_or(about.seconds), 10.0),
        studied,
        shots: cuts.len(),
        pace: round(median(&lengths), 10.0),
        frames: shots.into_iter().map(|(_, file)| file).collect(),
    })
}

fn round(number: f64, steps: f64) -> f64 {
    (number * steps).round_ties_even() / steps
}

/// How much the picture changes, twelve times a second: the second and a number from 0 to 1.
fn changes(source: &Path, seconds: f64, stop: &Stop) -> Result<Vec<(f64, f64)>> {
    static CHANGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"pts_time:([\d.]+)\s+lavfi\.scene_score=([\d.]+)").unwrap());
    let look = "fps=12,scale=240:-2,select='gte(scene,0)',metadata=print:file=-";
    let mut words = arguments!["-t", seconds.to_string(), "-i", source, "-an", "-vf", look];
    words.extend(arguments!["-f", "null", "-"]);
    let printed = match Run::ffmpeg(words).patience(Duration::from_secs(240)).wait(stop) {
        Err(ProgramError::Failed { .. }) => return Err(Error::NoPicture),
        done => done?.output,
    };
    let printed = String::from_utf8_lossy(&printed);
    Ok(CHANGE.captures_iter(&printed).filter_map(|c| Some((c[1].parse().ok()?, c[2].parse().ok()?))).collect())
}

/// When each shot starts. In filmed footage a cut is a hard jump. An animation changes its scenes much
/// more gently: there a cut stands out against the frames around it.
fn cuts(changes: &[(f64, f64)], length: f64) -> Vec<f64> {
    let mut cuts = vec![0.0];
    for (i, &(time, change)) in changes.iter().enumerate() {
        let before = &changes[i.saturating_sub(6)..i];
        let after = &changes[i + 1..(i + 7).min(changes.len())];
        let around: Vec<f64> = before.iter().chain(after).map(|(_, change)| *change).collect();
        let highest = around.iter().copied().fold(0.0, f64::max);
        let stands_out = change > SOFT_CUT && change > 4.0 * median(&around) + 0.02 && change >= highest;
        let last = cuts.last().copied().unwrap_or_default();
        if (change > HARD_CUT || stands_out) && time - last > 0.4 && length - time > 0.25 {
            cuts.push(time);
        }
    }
    cuts
}

fn lengths(cuts: &[f64], length: f64) -> Vec<f64> {
    let ends = cuts.iter().skip(1).copied().chain([length]);
    cuts.iter().zip(ends).map(|(start, end)| end - start).collect()
}

/// 0 for no numbers.
fn median(numbers: &[f64]) -> f64 {
    let mut sorted = numbers.to_vec();
    sorted.sort_by(f64::total_cmp);
    match (sorted.len(), sorted.len() / 2) {
        (0, _) => 0.0,
        (count, middle) if count % 2 == 1 => sorted[middle],
        (_, middle) => (sorted[middle - 1] + sorted[middle]) / 2.0,
    }
}

/// Twelve moments: one in each shot, once its picture is complete. The longest gaps get the rest.
fn moments(cuts: &[f64], length: f64) -> Vec<f64> {
    let starts = cuts.iter().zip(lengths(cuts, length));
    let mut moments: Vec<f64> = starts.map(|(start, seconds)| start + (seconds * 0.6).min(2.5)).collect();
    if moments.len() > MOMENTS {
        let step = (moments.len() - 1) as f64 / (MOMENTS - 1) as f64;
        moments = (0..MOMENTS).map(|i| moments[(i as f64 * step).round_ties_even() as usize]).collect();
    }
    while moments.len() < MOMENTS {
        let mut ends = moments.clone();
        ends.push(length - 0.1);
        ends.sort_by(f64::total_cmp);
        let mut widest = 0;
        for i in 1..ends.len() - 1 {
            if ends[i + 1] - ends[i] > ends[widest + 1] - ends[widest] {
                widest = i;
            }
        }
        moments.push((ends[widest] + ends[widest + 1]) / 2.0);
        moments.sort_by(f64::total_cmp);
    }
    moments
}

/// Two seconds in a row of a shot that lasts long enough.
fn motion(cuts: &[f64], lengths: &[f64]) -> Vec<f64> {
    let mut longest = 0;
    for i in 1..lengths.len() {
        if lengths[i].min(3.0) > lengths[longest].min(3.0) {
            longest = i;
        }
    }
    (0..MOMENTS).map(|i| cuts[longest] + i as f64 / MOTION_PER_SECOND).collect()
}

/// Takes pictures out of a video: the time to write on each one, the time to look at, and its file.
/// Moments that cannot be read are left out.
fn grab(source: &Path, wanted: Vec<(f64, f64, PathBuf)>, width: u32, stop: &Stop) -> Result<Vec<(f64, PathBuf)>> {
    for row in wanted.chunks(IN_A_ROW as usize) {
        thread::scope(|threads| {
            for (_, time, file) in row {
                let mut words = arguments!["-ss", format!("{time:.2}"), "-i", source, "-frames:v", "1"];
                words.extend(arguments!["-vf", format!("scale={width}:-2"), "-q:v", "3", "-update", "1", file]);
                threads.spawn(|| Run::ffmpeg(words).patience(Duration::from_secs(40)).wait(stop));
            }
        });
        stop.check()?;
    }
    Ok(wanted.into_iter().filter(|(_, _, file)| file.is_file()).map(|(time, _, file)| (time, file)).collect())
}

/// Pictures with their times above them, four in a row.
fn write_sheet(pictures: &[(f64, PathBuf)], target: &Path) -> Result<()> {
    let mut opened = Vec::new();
    for (time, file) in pictures {
        opened.push((time, image::open(file).map_err(|_| Error::NoPicture)?.to_rgb8()));
    }
    let Some((width, height)) = opened.first().map(|(_, picture)| picture.dimensions()) else {
        return Err(Error::NoPicture);
    };
    let height = (CELL * height / width.max(1)).max(1);
    let rows = (opened.len() as u32).div_ceil(IN_A_ROW);
    let size = (IN_A_ROW * (CELL + GAP), rows * (height + LABEL + GAP));
    let mut sheet = RgbImage::from_pixel(size.0, size.1, image::Rgb([17; 3]));
    for (i, (time, picture)) in (0..).zip(&opened) {
        let (x, y) = (i % IN_A_ROW * (CELL + GAP), i / IN_A_ROW * (height + LABEL + GAP));
        let picture = imageops::resize(picture, CELL, height, FilterType::Triangle);
        imageops::replace(&mut sheet, &picture, x.into(), (y + LABEL).into());
        digits::write(&mut sheet, &format!("{}.  {time:.1}s", i + 1), (x + 6, y + 6), 3);
    }
    write_jpeg(&sheet, target)
}

/// Scenes of a finished video next to each other, so that one look is enough.
pub fn scene_sheet(pictures: &[PathBuf], target: &Path) -> Result<()> {
    const HEIGHT: u32 = 480;
    let mut opened = Vec::new();
    for file in pictures.iter().take(MOMENTS) {
        let picture = image::open(file).map_err(|_| Error::DamagedPicture)?.to_rgb8();
        let width = (picture.width() * HEIGHT / picture.height().max(1)).max(1);
        opened.push(imageops::resize(&picture, width, HEIGHT, FilterType::CatmullRom));
    }
    let first = opened.first().ok_or(Error::DamagedPicture)?;
    let in_a_row = (opened.len() as u32).min(if first.width() > HEIGHT { 3 } else { 6 });
    let width = opened.iter().map(RgbImage::width).max().unwrap_or_default() + GAP;
    let rows = (opened.len() as u32).div_ceil(in_a_row);
    let mut sheet = RgbImage::from_pixel(in_a_row * width, rows * (HEIGHT + GAP), image::Rgb([255; 3]));
    for (i, picture) in (0..).zip(&opened) {
        let (x, y) = (i % in_a_row * width, i / in_a_row * (HEIGHT + GAP));
        imageops::replace(&mut sheet, picture, x.into(), y.into());
    }
    write_jpeg(&sheet, target)
}

fn write_jpeg(picture: &RgbImage, target: &Path) -> Result<()> {
    let mut file = Vec::new();
    picture.write_with_encoder(JpegEncoder::new_with_quality(&mut file, 87)).map_err(io::Error::other)?;
    Ok(fs::write(target, file)?)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        length: f64,
        known: Option<f64>,
        scores: Vec<(f64, f64)>,
        studied: f64,
        shots: usize,
        pace: f64,
        frames: Vec<f64>,
        motion: Vec<f64>,
    }

    #[test]
    fn measures_like_the_python_code() {
        let cases: BTreeMap<String, Case> = serde_json::from_str(include_str!("../tests/fixtures/study.json")).unwrap();
        for (name, case) in cases {
            let most = if case.known.unwrap_or(case.length) > LONG { LEARNED_PART } else { LONG };
            assert_eq!(case.length.min(most), case.studied, "{name}");
            let cuts = cuts(&case.scores, case.studied);
            let lengths = lengths(&cuts, case.studied);
            assert_eq!((cuts.len(), round(median(&lengths), 10.0)), (case.shots, case.pace), "{name}");
            let near = |ours: Vec<f64>, theirs: &[f64]| {
                ours.len() == theirs.len() && ours.iter().zip(theirs).all(|(a, b)| (a - b).abs() < 0.006)
            };
            assert!(near(moments(&cuts, case.studied), &case.frames), "{name}");
            assert!(near(motion(&cuts, &lengths), &case.motion), "{name}");
        }
    }

    #[test]
    fn a_video_is_measured_and_its_pictures_are_put_together() {
        let folder = tempfile::tempdir().unwrap();
        let (source, stop) = (folder.path().join("a.mp4"), Stop::default());
        // three shots of two seconds
        let scene = |color: &str| format!("color=c={color}:s=360x640:d=2:r=24");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            scene("red"),
            "-f",
            "lavfi",
            "-i",
            scene("white"),
            "-f",
            "lavfi",
            "-i",
            scene("blue"),
            "-filter_complex",
            "concat=n=3",
            "-pix_fmt",
            "yuv420p",
            &source
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let study = study(&source, None, folder.path(), &stop).unwrap();
        assert_eq!((study.size, study.duration, study.shots, study.pace), ((360, 640), 6.0, 3, 2.0));
        assert_eq!(study.frames.len(), 12);
        for name in ["shots.jpg", "motion.jpg"] {
            let sheet = image::open(folder.path().join(name)).unwrap();
            assert_eq!((sheet.width(), sheet.height()), (1472, 3 * 680), "{name}");
        }
        let scenes = folder.path().join("scenes.jpg");
        scene_sheet(&study.frames[..7], &scenes).unwrap();
        let scenes = image::open(scenes).unwrap();
        assert_eq!((scenes.width(), scenes.height()), (6 * 278, 2 * 488));

        fs::write(&source, "no video").unwrap();
        assert!(matches!(super::study(&source, None, folder.path(), &stop), Err(Error::NoPicture)));
    }
}
