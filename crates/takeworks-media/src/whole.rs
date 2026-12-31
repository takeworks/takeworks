//! A whole file of the user, copied so that it can be cut to the picture. The original is never changed.

use std::{
    fs,
    path::{Path, PathBuf},
    process,
    time::Duration,
};

use takeworks_library::{FootageKind, colour_options, probe};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_sound::{Wav, WavFile};

use crate::{
    Error, Result,
    clip::{clip_file, copy_clear, copy_picture},
    shown::{COPY_COLOURS, COPY_TAGS},
};

/// Pictures in a second of every copy.
const FPS: f64 = 30.0;
/// Bytes that a second of a copy takes, generously.
const PICTURE_BYTES: f64 = 1_300_000.0;
const SOUND_BYTES: f64 = 192_000.0;
const PHOTO_BYTES: f64 = 3_000_000.0;
/// The most small pictures on the strip of a clip, and how many are in a row.
const MOST_TILES: f64 = 400.0;
const IN_A_ROW: usize = 20;
/// Points of the outline of a sound, for each second.
const PEAKS: u32 = 25;

/// The same as [`COLOURS`] at the end of a filter. What a picture says about itself goes before the words for the encoder.
pub(crate) const TAGS: &str = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
/// The colours of every finished video.
pub(crate) const COLOURS: [&str; 6] = ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"];

/// A file to copy.
#[derive(Debug, Clone, Copy)]
pub struct Whole<'a> {
    /// The original.
    pub source: &'a Path,
    /// What it is.
    pub kind: FootageKind,
    /// Its length in seconds.
    pub seconds: f64,
    /// The folder of the video.
    pub video: &'a Path,
    /// Name of the copy, without its extension.
    pub clip: &'a str,
}

/// A copy that is ready.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Copied {
    /// Pictures in it. 0 for a photo.
    pub frames: u32,
    /// Width and height.
    pub size: Option<(u32, u32)>,
    /// Whether it is a photo with clear parts. They are in a PNG next to the other copy.
    pub is_clear: bool,
    /// Bytes on the disk.
    pub bytes: u64,
}

/// About how many bytes a copy will take.
#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a size is a whole number")]
pub fn expected_bytes(kind: FootageKind, seconds: f64, has_sound: bool) -> u64 {
    let picture = if kind == FootageKind::Video { PICTURE_BYTES } else { 0.0 };
    let sound = if has_sound { SOUND_BYTES } else { 0.0 };
    if kind == FootageKind::Image { PHOTO_BYTES as u64 } else { (seconds.max(0.0) * (picture + sound)) as u64 }
}

/// A clip name that is not in use, made from the name of a file.
pub fn free_clip_name(name: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let base = crate::clip::base(name);
    let names = (1..).map(|number| format!("{base}-{number}"));
    names.into_iter().find(|name| !is_taken(name)).unwrap_or(base)
}

impl Whole<'_> {
    /// Copies its sound. This is quick, so it is done first.
    pub fn copy_sound(&self, stop: &Stop) -> Result<()> {
        let target = clip_file(self.video, self.clip, FootageKind::Audio);
        make_folder(self.video, &target)?;
        // sound that begins later than the picture stays later
        let words = arguments!["-i", self.source, "-map", "0:a:0", "-map_metadata", "-1", "-ac", "2"];
        let half = half_of(&target, "wav");
        let more = arguments!["-ar", "48000", "-af", "aresample=async=1:first_pts=0", "-c:a", "pcm_s16le", &half];
        if let Err(e) = run([words, more].concat(), stop, |_| ()) {
            let _ = fs::remove_file(half);
            return Err(e);
        }
        Ok(fs::rename(half, target)?)
    }

    /// Copies its picture. `hear` gets how much is done, from 0 to 1.
    pub fn copy_picture(&self, stop: &Stop, mut hear: impl FnMut(f64) + Send + 'static) -> Result<()> {
        let target = clip_file(self.video, self.clip, self.kind);
        make_folder(self.video, &target)?;
        if self.kind == FootageKind::Image {
            copy_picture(self.source, &target, stop)?;
            return copy_clear(self.source, &target.with_extension("png"), stop);
        }
        // one side of an unusual clip may be odd, and the encoder takes only even ones
        let size = "'if(gt(iw,ih),-2,trunc(min(1080,iw)/2)*2)':'if(gt(iw,ih),trunc(min(1080,ih)/2)*2,-2)'";
        let colours = colour_options(self.source);
        let shape = format!("fps=30:start_time=0,scale={size}:{colours},format=yuv420p,setsar=1,{COPY_TAGS}");
        let half = half_of(&target, "mp4");
        let mut words = arguments!["-i", self.source, "-map", "0:v:0", "-an", "-map_metadata", "-1", "-vf", shape];
        words.extend(arguments!["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-g", "15"]);
        words.extend(COPY_COLOURS.map(Into::into));
        words.extend(arguments!["-movflags", "+faststart", "-progress", "pipe:1", &half]);
        let seconds = self.seconds.max(0.1);
        let done = run(words, stop, move |line| {
            let time = line.strip_prefix("out_time_us=").and_then(|time| time.parse::<f64>().ok());
            if let Some(time) = time {
                hear((time / 1e6 / seconds).clamp(0.0, 1.0));
            }
        });
        if let Err(e) = done {
            let _ = fs::remove_file(half);
            return Err(e);
        }
        Ok(fs::rename(half, target)?)
    }

    /// Looks at the copies, and draws what the timeline shows of them: small pictures and the outline of the sound.
    pub fn finish(&self, stop: &Stop) -> Result<Copied> {
        let sound = clip_file(self.video, self.clip, FootageKind::Audio);
        let mut copied = Copied { bytes: length(&sound), ..Copied::default() };
        let (mut step, mut tiles) = (0, 0);
        if self.kind != FootageKind::Audio {
            let picture = clip_file(self.video, self.clip, self.kind);
            copied.size = probe(&picture).size;
            copied.bytes += length(&picture);
            if self.kind == FootageKind::Image {
                let clear = picture.with_extension("png");
                copied.is_clear = clear.is_file();
                copied.bytes += length(&clear);
            }
            if copied.size.is_none() {
                return Err(Error::NoPicture);
            }
            if self.kind == FootageKind::Video {
                copied.frames = count_pictures(&picture, stop)?;
                (step, tiles) = self.draw_strip(&picture, copied.frames, stop)?;
            }
        } else {
            copied.frames = to_u32(WavFile::open(&sound)?.seconds() * FPS);
        }
        let peaks = if sound.is_file() { peaks(&sound)? } else { Vec::new() };
        let about = serde_json::json!({"step": step, "tiles": tiles, "row": IN_A_ROW, "rate": PEAKS, "peaks": peaks});
        let target = self.video.join("web/clips").join(format!("{}.json", self.clip));
        make_folder(self.video, &target)?;
        fs::write(target, about.to_string())?;
        Ok(copied)
    }

    /// Small pictures of a clip in one file. The answer: seconds from one to the next, and how many there are.
    fn draw_strip(&self, picture: &Path, frames: u32, stop: &Stop) -> Result<(u32, usize)> {
        let seconds = f64::from(frames) / FPS;
        let step = to_u32((seconds / MOST_TILES).ceil()).max(1);
        let tiles = to_u32((seconds / f64::from(step)).ceil()).max(1) as usize;
        let target = self.video.join("web/clips").join(format!("{}-strip.jpg", self.clip));
        let filter = format!("fps=1/{step}:round=up,scale=-2:96,tile={IN_A_ROW}x{}", tiles.div_ceil(IN_A_ROW));
        // there is a whole picture every half second, so nothing between them is read
        let words = arguments!["-skip_frame", "nokey", "-i", picture, "-vf", filter, "-frames:v", "1"];
        run([words, arguments!["-q:v", "4", "-update", "1", target]].concat(), stop, |_| ())?;
        Ok((step, tiles))
    }
}

/// The light copy of a clip, for a computer that stutters: about a fifth of the pixels.
pub fn light_file(video: &Path, clip: &str) -> PathBuf {
    clip_file(video, &format!("{clip}-light"), FootageKind::Video)
}

/// Makes the light copy of a clip from its copy, picture by picture. Only the preview plays it, never the export.
pub fn copy_light(video: &Path, clip: &str, stop: &Stop) -> Result<()> {
    let target = light_file(video, clip);
    let shape = format!(
        "scale='if(gt(iw,ih),-2,trunc(min(480,iw)/2)*2)':'if(gt(iw,ih),trunc(min(480,ih)/2)*2,-2)',setsar=1,{COPY_TAGS}"
    );
    let half = half_of(&target, "mp4");
    let mut words = arguments!["-i", clip_file(video, clip, FootageKind::Video), "-an", "-vf", shape];
    // two threads leave the rest of the computer to the preview that plays meanwhile
    words.extend(arguments!["-c:v", "libx264", "-preset", "veryfast", "-crf", "26", "-g", "15", "-threads", "2"]);
    words.extend(COPY_COLOURS.map(Into::into));
    words.extend(arguments!["-movflags", "+faststart", &half]);
    if let Err(e) = run(words, stop, |_| ()) {
        let _ = fs::remove_file(half);
        return Err(e);
    }
    Ok(fs::rename(half, target)?)
}

fn run(words: Vec<std::ffi::OsString>, stop: &Stop, hear: impl FnMut(&str) + Send + 'static) -> Result<()> {
    // half an hour of film on a slow computer
    match Run::ffmpeg(words).patience(Duration::from_secs(4 * 3600)).wait_and_hear(stop, hear) {
        Ok(_) => Ok(()),
        Err(ProgramError::Failed { reason, .. }) => {
            takeworks_video::diagnostic!("a file could not be copied: {reason}");
            Err(Error::NoPicture)
        }
        Err(e) => Err(e.into()),
    }
}

/// Makes the folder for a file, unless the video itself is gone.
fn make_folder(video: &Path, file: &Path) -> Result<()> {
    if !video.is_dir() {
        return Err(ProgramError::Stopped.into());
    }
    Ok(fs::create_dir_all(file.parent().unwrap_or(video))?)
}

/// Where a copy is written until it is whole. The number of this process is in it: when the app is killed, the program
/// that writes may go on for a while, and must not write into the file of the next one. What such a one left goes.
fn half_of(target: &Path, kind: &str) -> PathBuf {
    let start = format!("{}.", target.file_stem().unwrap_or_default().to_string_lossy());
    let end = format!("part.{kind}");
    for file in target.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        if name.starts_with(&start) && name.ends_with(&end) {
            let _ = fs::remove_file(file.path());
        }
    }
    target.with_extension(format!("{}.{end}", process::id()))
}

fn length(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |about| about.len())
}

/// How many pictures a file has.
pub(crate) fn count_pictures(file: &Path, stop: &Stop) -> Result<u32> {
    let mut words = arguments!["-v", "error", "-select_streams", "v:0", "-count_packets"];
    words.extend(arguments!["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", file]);
    let printed = Run::new("ffprobe", words).wait(stop)?.output;
    let count = String::from_utf8_lossy(&printed).trim().trim_end_matches(',').parse().unwrap_or(0);
    if count == 0 { Err(Error::NoPicture) } else { Ok(count) }
}

/// The loudest moment of each small stretch, from 0 to 100.
fn peaks(sound: &Path) -> Result<Vec<u32>> {
    let sound = Wav::read(sound)?;
    let stretch = (sound.rate / PEAKS).max(1) as usize * sound.channels;
    let loudest = |part: &[i16]| part.iter().map(|sample| u32::from(sample.unsigned_abs())).max().unwrap_or(0);
    Ok(sound.samples.chunks(stretch).map(|part| loudest(part) * 100 / 32768).collect())
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "it is never below 0 and never large")]
fn to_u32(number: f64) -> u32 {
    number as u32
}
