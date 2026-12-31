//! Draws a clip picture by picture and writes the file.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

use serde::Deserialize;
use takeworks_programs::{Error as ProgramError, Group, Run, Stop, arguments, command, last_words};

use crate::{Clip, Error, FPS, Fonts, HEIGHT, Painter, Picture, Result, Style, WIDTH};

/// Where the speaker is in a picture.
#[derive(Debug, Clone)]
pub struct Mask {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// How much of every pixel is the speaker, up to 255.
    pub shares: Vec<u8>,
}

/// A clip on its way to a file.
#[derive(Debug)]
pub struct Film<'a> {
    /// The long video.
    pub source: &'a Path,
    /// What is shown.
    pub clip: &'a Clip,
    /// How it is drawn.
    pub style: Style,
    /// The fonts.
    pub fonts: &'a Fonts,
    /// The program that finds the speaker. A style that needs it draws words in front without it.
    pub finder: Option<PathBuf>,
}

impl Film<'_> {
    /// Writes the video, and a strip of ten pictures of it next to it.
    pub fn write(&self, target: &Path, stop: &Stop) -> Result<()> {
        let (width, height) = (self.clip.scene.width as u32, self.clip.scene.height as u32);
        let mut painter = Painter::new(self.clip, self.fonts);
        let mut finder = match &self.finder {
            Some(program) if self.style.needs_mask() => Some(Finder::start(program, width, height)?),
            _ => None,
        };
        let mut encoder = self.encoder(target)?;
        let mut levels: Option<[u8; 256]> = None;
        let (mut drawn, mut seconds) = (0_u32, 0.0);
        for &(from, to) in &self.clip.ranges {
            seconds += to - from;
            let mut footage = self.decoder((from, to), (width, height))?;
            let mut frame = vec![0; (width * height * 4) as usize];
            let mut next = frame.clone();
            let (mut has_frame, mut is_over, mut step) = (false, false, 0_u32);
            while drawn < (seconds * f64::from(FPS)).round_ties_even() as u32 {
                stop.check()?;
                // the picture may end a little before the sound: then the last one stays
                is_over = is_over || footage.output.read_exact(&mut next).is_err();
                if !is_over {
                    std::mem::swap(&mut frame, &mut next);
                    let levels = levels.get_or_insert_with(|| brighter(&frame));
                    for pixel in frame.as_chunks_mut::<4>().0 {
                        pixel[..3].iter_mut().for_each(|channel| *channel = levels[usize::from(*channel)]);
                    }
                    has_frame = true;
                }
                if !has_frame {
                    return Err(Error::NoPicture);
                }
                let picture = Picture { width, height, pixels: &frame };
                let mask = finder.as_mut().map(|finder| finder.find(picture)).transpose()?;
                let at = f64::from(drawn) / f64::from(FPS);
                let source = from + f64::from(step) / f64::from(FPS);
                let page = painter.draw(self.style, picture, (at, source), mask.as_ref())?;
                if encoder.input.write_all(&page).is_err() {
                    return Err(encoder.finish().err().unwrap_or(Error::NoPicture));
                }
                (drawn, step) = (drawn + 1, step + 1);
            }
        }
        encoder.finish()?;
        self.check(target, stop)
    }

    fn encoder(&self, target: &Path) -> Result<Encoder> {
        let mut graph = String::new();
        for (n, (from, to)) in self.clip.ranges.iter().enumerate() {
            // very short fades, so that a cut does not click
            let fade = (to - from - 0.012).max(0.0);
            graph += &format!(
                "[1:a]atrim={from:.3}:{to:.3},asetpts=PTS-STARTPTS,afade=in:d=0.012,afade=out:st={fade:.3}:d=0.012[a{n}];"
            );
        }
        (0..self.clip.ranges.len()).for_each(|n| graph += &format!("[a{n}]"));
        graph += &format!("concat=n={}:v=0:a=1,loudnorm=I=-14:TP=-1.5:LRA=11[a]", self.clip.ranges.len());
        let mut words = arguments!["-hide_banner", "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgba"];
        words.extend(arguments!["-s", format!("{WIDTH}x{HEIGHT}"), "-r", FPS.to_string(), "-i", "-"]);
        words.extend(arguments!["-i", self.source, "-filter_complex", graph, "-map", "0:v", "-map", "[a]"]);
        words.extend(arguments!["-ar", "48000", "-c:v", "libx264", "-crf", "19", "-preset", "veryfast"]);
        words.extend(arguments!["-threads", "3", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"]);
        words.extend(arguments!["-movflags", "+faststart", target]);
        let mut child = start("ffmpeg".as_ref(), words, Stdio::null(), Stdio::piped())?;
        let mut errors = child.stderr.take();
        let errors = thread::spawn(move || {
            let mut text = String::new();
            errors.as_mut().map(|pipe| pipe.read_to_string(&mut text));
            text
        });
        let input = child.stdin.take().ok_or(Error::NoPicture)?;
        Ok(Encoder { input, child: Running::new(child), errors })
    }

    fn decoder(&self, (from, to): (f64, f64), (width, height): (u32, u32)) -> Result<Decoder> {
        let mut words = arguments!["-hide_banner", "-v", "error", "-ss", format!("{from:.3}")];
        words.extend(arguments!["-t", format!("{:.3}", to - from + 0.1), "-i", self.source]);
        words.extend(arguments!["-vf", format!("fps={FPS},scale={width}:{height}"), "-an"]);
        words.extend(arguments!["-f", "rawvideo", "-pix_fmt", "rgba", "-"]);
        let mut child = start("ffmpeg".as_ref(), words, Stdio::piped(), Stdio::null())?;
        let output = child.stdout.take().ok_or(Error::NoPicture)?;
        Ok(Decoder { output, _child: Running::new(child) })
    }

    /// Looks at the finished file.
    fn check(&self, target: &Path, stop: &Stop) -> Result<()> {
        #[derive(Deserialize)]
        struct About {
            streams: Vec<Stream>,
        }
        #[derive(Deserialize)]
        struct Stream {
            codec_type: String,
            duration: Option<String>,
        }
        let words = arguments!["-v", "error", "-show_entries", "stream=codec_type,duration", "-of", "json", target];
        let printed = Run::new("ffprobe", words).wait(stop)?.output;
        let streams = serde_json::from_slice::<About>(&printed).map(|about| about.streams).unwrap_or_default();
        let length = |kind: &str| {
            let stream = streams.iter().find(|stream| stream.codec_type == kind);
            stream.and_then(|stream| stream.duration.as_ref()?.parse::<f64>().ok()).unwrap_or(0.0)
        };
        let (picture, sound) = (length("video"), length("audio"));
        if picture <= 0.0 || (picture - sound).abs() > 0.25 {
            return Err(Error::Uneven { picture, sound });
        }
        let filter = format!("fps=10/{:.2},scale=216:-2,tile=10x1", self.clip.duration);
        let strip = target.with_extension("jpg");
        Run::ffmpeg(arguments!["-i", target, "-vf", filter, "-frames:v", "1", strip])
            .patience(Duration::from_secs(120))
            .wait(stop)?;
        Ok(())
    }
}

fn start(program: &Path, words: Vec<std::ffi::OsString>, output: Stdio, errors: Stdio) -> Result<Child> {
    let input = Stdio::piped();
    let child = command(program).args(words).stdin(input).stdout(output).stderr(errors).spawn();
    child.map_err(|reason| {
        let program = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        ProgramError::NotStarted { program, reason }.into()
    })
}

/// A program that is stopped when nobody needs it any more.
#[derive(Debug)]
struct Running {
    child: Child,
    group: Option<Group>,
}

impl Running {
    fn new(child: Child) -> Self {
        Self { group: Some(Group::new(Some(child.id()))), child }
    }

    /// Waits until it ends by itself. Whether it did its work.
    fn wait(mut self) -> std::io::Result<bool> {
        let status = self.child.wait()?;
        if let Some(group) = self.group.take() {
            group.ended();
        }
        Ok(status.success())
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(Some(_))) {
            if let Some(group) = self.group.take() {
                group.ended();
            }
            return;
        }
        drop(self.group.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Decoder {
    output: ChildStdout,
    _child: Running,
}

struct Encoder {
    input: ChildStdin,
    child: Running,
    errors: JoinHandle<String>,
}

impl Encoder {
    /// Everything was drawn: waits for the end of the file.
    fn finish(self) -> Result<()> {
        drop(self.input);
        let is_done = self.child.wait()?;
        let errors = self.errors.join().unwrap_or_default();
        let failed = || ProgramError::Failed { program: "ffmpeg".into(), reason: last_words(&errors) };
        if is_done { Ok(()) } else { Err(failed().into()) }
    }
}

/// Finds the speaker, one picture after the other.
struct Finder {
    input: ChildStdin,
    output: ChildStdout,
    /// Its pictures are smaller.
    size: (u32, u32),
    _child: Running,
}

impl Finder {
    fn start(program: &Path, width: u32, height: u32) -> Result<Self> {
        let size = (960, 960 * height / width.max(1) / 2 * 2);
        let words = arguments![size.0.to_string(), size.1.to_string()];
        let mut child = start(program, words, Stdio::piped(), Stdio::null())?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let child = Running::new(child);
        let (input, output) = pipes.ok_or(Error::NoPicture)?;
        Ok(Self { input, output, size, _child: child })
    }

    fn find(&mut self, picture: Picture<'_>) -> Result<Mask> {
        let (width, height) = self.size;
        let mut small = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let (x, y) = (x * picture.width / width, y * picture.height / height);
                let at = (y * picture.width + x) as usize * 4;
                // it reads blue first
                let [red, green, blue] = [0, 1, 2].map(|channel| picture.pixels[at + channel]);
                small.extend([blue, green, red, 255]);
            }
        }
        self.input.write_all(&small)?;
        self.input.flush()?;
        let mut size = [0; 8];
        self.output.read_exact(&mut size)?;
        let side = |from: usize| u32::from_le_bytes([size[from], size[from + 1], size[from + 2], size[from + 3]]);
        let (width, height) = (side(0), side(4));
        if width == 0 || height == 0 || width > 8000 || height > 8000 {
            return Ok(Mask { width: 16, height: 16, shares: vec![0; 256] });
        }
        let mut shares = vec![0; (width * height) as usize];
        self.output.read_exact(&mut shares)?;
        Ok(Mask { width, height, shares })
    }
}

/// The new value of every shade. A dark picture gets a little brighter, any other stays.
fn brighter(frame: &[u8]) -> [u8; 256] {
    let (mut sum, mut count) = (0.0, 0.0_f64);
    for pixel in frame.as_chunks::<4>().0.iter().step_by(97) {
        sum += pixel[..3].iter().map(|&channel| f64::from(channel)).sum::<f64>();
        count += 3.0;
    }
    let mean = (sum / count.max(1.0) / 255.0).max(1e-6);
    let strength = (mean.ln() / 0.46_f64.ln()).clamp(1.0, 1.35);
    std::array::from_fn(|shade| (255.0 * (shade as f64 / 255.0).powf(1.0 / strength) + 0.5) as u8)
}

#[cfg(test)]
mod tests {
    use super::brighter;

    #[test]
    fn only_dark_pictures_get_brighter() {
        assert_eq!(brighter(&[200; 4000])[100], 100);
        let dark = brighter(&[30; 4000]);
        assert!(dark[100] > 120 && dark[0] == 0 && dark[255] == 255);
    }
}
