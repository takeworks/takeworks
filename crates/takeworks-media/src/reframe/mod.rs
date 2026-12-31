//! Turns a wide cut into another frame shape: the picture follows the people who speak, and large
//! text or a drawing in it stays whole.

mod shot;

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};

use self::shot::{Area, Layout, Look, Sides, Thumbnail};
use crate::Result;

/// Frames of a cut in a second.
const RATE: f64 = 30.0;
/// The size of the small pictures that show where a drawing is, and how many there are in a second.
const THUMBNAIL: (usize, usize) = (192, 108);
const THUMBNAILS: f64 = 3.0;
/// The shortest shot, in frames.
const SHORTEST: u32 = 8;

/// Width and height in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Pixels in a row.
    pub width: u32,
    /// Rows.
    pub height: u32,
}

/// Every wide cut has this size.
const WIDE: Size = Size { width: 1920, height: 1080 };

/// What to turn into what.
#[derive(Debug)]
pub struct Reframe {
    /// The wide cut, 1920x1080 at 30 frames a second.
    pub wide: PathBuf,
    /// Its length in seconds.
    pub duration: f64,
    /// The frames where the app joined two pieces.
    pub joins: Vec<u32>,
    /// The new video.
    pub target: PathBuf,
    /// Its size.
    pub frame: Size,
    /// The program that finds faces and reads text. Without it the app finds the faces itself and reads no text.
    pub finder: Option<PathBuf>,
}

/// One camera shot: its first frame, the frame after its last, and how many parts are shown.
pub type Segment = (u32, u32, usize);

/// Writes the video in its new frame. `say` hears what is being done.
pub fn reframe(job: &Reframe, stop: &Stop, say: &dyn Fn(&str)) -> Result<Vec<Segment>> {
    let shape = f64::from(job.frame.width) / f64::from(job.frame.height);
    if (shape - 16.0 / 9.0).abs() < 0.02 {
        fs::copy(&job.wide, &job.target)?;
        return Ok(Vec::new());
    }
    say("Finding faces to reframe the shot");
    let found = ask_finder(job, stop, "4", None)?;
    let quick = looks(&found["text"]);
    let faces = if job.finder.is_some() { looks(&found["faces"]) } else { find_faces(job, stop)? };
    let shots = shots(job, stop)?;
    let seconds = |(start, end): (u32, u32)| (f64::from(start) / RATE, f64::from(end) / RATE);

    let mut worth: Vec<f64> = shots.iter().flat_map(|shot| shot::worth_reading(seconds(*shot), &quick)).collect();
    worth.sort_by(f64::total_cmp);
    worth.dedup();
    let text = if worth.is_empty() {
        quick
    } else {
        say("Reading text in the footage");
        let times: Vec<String> = worth.iter().map(f64::to_string).collect();
        looks(&ask_finder(job, stop, "read", Some(times.join(",")))?["text"])
    };
    let pixels = thumbnails(&job.wide, stop)?;
    let pixels = pixels.as_chunks::<3>().0;
    let pictures: Vec<Thumbnail> = pixels
        .as_chunks::<{ THUMBNAIL.0 * THUMBNAIL.1 }>()
        .0
        .iter()
        .map(|pixels| Thumbnail { pixels, width: THUMBNAIL.0 })
        .collect();

    let names = |letter: &str| (0..shots.len()).map(|i| format!("[{letter}{i}]")).collect::<String>();
    let mut filters = vec![format!("[0:v]split={}{}", shots.len(), names("s"))];
    let mut segments = Vec::new();
    for (i, frames) in shots.iter().enumerate() {
        let (start, end) = seconds(*frames);
        let inside = |look: &&Look| start + 0.05 <= look.at && look.at < end - 0.03;
        let mut people: Vec<&Look> = faces.iter().filter(inside).collect();
        if people.is_empty() {
            people = faces.iter().filter(|look| (look.at - (start + end) / 2.0).abs() < 0.3).collect();
        }
        let mut still: Vec<Thumbnail> = Vec::new();
        let inside_thumb = |j: usize| (start + 0.3..end - 0.1).contains(&(j as f64 / THUMBNAILS));
        still.extend(pictures.iter().enumerate().filter(|(j, _)| inside_thumb(*j)).map(|(_, picture)| picture));
        if still.is_empty() {
            let middle = (((start + end) / 2.0) * THUMBNAILS).round_ties_even() as usize;
            if let Some(picture) = pictures.get(middle) {
                still.push(*picture);
            }
        }
        let drawing = if people.iter().all(|look| look.found.is_empty()) { shot::drawing(&still, WIDE) } else { None };
        let words = shot::big_text(&text.iter().filter(inside).collect::<Vec<_>>(), WIDE);
        let crops = shot::people(&people, shape, WIDE);
        let layout = shot::layout(crops, &people, Sides::join(words, drawing), shape, WIDE);
        let layout = shot::avoid_split_black(layout, &people, &still, shape, WIDE);
        segments.push((frames.0, frames.1, if let Layout::Fill(parts) = &layout { parts.len() } else { 1 }));
        let color = drawing.map(|_| shot::background(&still));
        let trim = format!("trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", frames.0, frames.1);
        let path = match &layout {
            Layout::Fill(parts) if parts.len() == 1 => shot::follow(&people, parts[0], start, WIDE),
            _ => Vec::new(),
        };
        if let (Layout::Fill(parts), false) = (&layout, path.is_empty()) {
            filters.push(shot::moving(i, &trim, parts[0], &path, job.frame));
        } else {
            filters.extend(shot::filters(i, &trim, &layout, job.frame, color.as_deref()));
        }
    }
    filters.push(format!("{}concat=n={}:v=1:a=0[v]", names("k"), shots.len()));
    say("Reframing around the speaker");
    // too long for the command line of a computer when there are many shots
    let script = job.wide.with_file_name("loc2.txt");
    fs::write(&script, filters.join(";\n"))?;
    let mut words = arguments!["-i", &job.wide, "-/filter_complex", &script, "-map", "[v]", "-r", "30"];
    words.extend(crate::quick_h264());
    words.extend(arguments!["-g", "10", "-bf", "0", "-pix_fmt", "yuv420p", "-movflags", "+faststart", &job.target]);
    Run::ffmpeg(words).patience(Duration::from_secs(900)).wait(stop)?;
    Ok(segments)
}

/// What the finder saw. A finder that fails is the same as one that sees nothing.
fn ask_finder(job: &Reframe, stop: &Stop, question: &str, more: Option<String>) -> Result<Value> {
    let Some(finder) = &job.finder else { return Ok(Value::Null) };
    let mut words = arguments![&job.wide, question];
    words.extend(more.map(Into::into));
    match Run::new(finder, words).patience(Duration::from_secs(300)).wait(stop) {
        Ok(printed) => Ok(serde_json::from_slice(&printed.output).unwrap_or_default()),
        Err(ProgramError::Stopped) => Err(ProgramError::Stopped.into()),
        Err(_) => Ok(Value::Null),
    }
}

/// The faces, on a system without a program that finds them. When it fails, the middle of the picture is shown.
fn find_faces(job: &Reframe, stop: &Stop) -> Result<Vec<Look>> {
    use takeworks_faces::{Error, Finder};
    let found = Finder::new().and_then(|finder| finder.look(&job.wide, (WIDE.width, WIDE.height), 4, stop));
    match found {
        Ok(looks) => Ok(looks.into_iter().map(|(at, found)| Look { at, found }).collect()),
        Err(Error::Program(ProgramError::Stopped)) => Err(ProgramError::Stopped.into()),
        Err(e) => {
            takeworks_video::diagnostic!("faces: {e}");
            Ok(Vec::new())
        }
    }
}

/// Reads `[[second, [x, y, width, height], ...], ...]`.
fn looks(found: &Value) -> Vec<Look> {
    let area = |value: &Value| -> Option<Area> { serde_json::from_value(value.clone()).ok() };
    let look = |value: &Value| {
        let (at, found) = value.as_array()?.split_first()?;
        Some(Look { at: at.as_f64()?, found: found.iter().filter_map(area).collect() })
    };
    found.as_array().into_iter().flatten().filter_map(look).collect()
}

/// The runs of one camera angle: where the app joined pieces and where the original changes camera.
fn shots(job: &Reframe, stop: &Stop) -> Result<Vec<(u32, u32)>> {
    let changes = "scale=320:-1,select='gt(scene,0.22)',metadata=print:key=lavfi.scene_score:file=-";
    let printed = Run::ffmpeg(arguments!["-i", &job.wide, "-vf", changes, "-an", "-f", "null", "-"])
        .patience(Duration::from_secs(300))
        .wait(stop)?;
    let printed = String::from_utf8_lossy(&printed.output).into_owned();
    let changes = printed.split_whitespace().filter_map(|word| word.strip_prefix("pts_time:")?.parse::<f64>().ok());
    let changes = changes.map(|at| (at * RATE).round_ties_even() as u32);
    let end = (job.duration * RATE).round_ties_even() as u32;
    Ok(runs(job.joins.iter().copied().chain(changes).collect(), end))
}

fn runs(mut starts: Vec<u32>, end: u32) -> Vec<(u32, u32)> {
    starts.sort_unstable();
    let mut kept = vec![0];
    for start in starts {
        if start >= kept[kept.len() - 1] + SHORTEST && start + SHORTEST <= end {
            kept.push(start);
        }
    }
    let ends = kept[1..].iter().copied().chain([end]);
    kept.iter().copied().zip(ends).collect()
}

fn thumbnails(wide: &Path, stop: &Stop) -> Result<Vec<u8>> {
    let small = format!("fps={THUMBNAILS},scale={}:{}", THUMBNAIL.0, THUMBNAIL.1);
    let words = arguments!["-i", wide, "-vf", small, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"];
    match Run::ffmpeg(words).patience(Duration::from_secs(120)).wait(stop) {
        Err(ProgramError::Stopped) => Err(ProgramError::Stopped.into()),
        // only drawings need these
        Err(_) => Ok(Vec::new()),
        Ok(printed) => Ok(printed.output),
    }
}

#[cfg(test)]
mod tests;
