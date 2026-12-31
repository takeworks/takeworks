//! Runs `ffmpeg` and `ffprobe` to read frames from a clip and write the grayscale mask video.

use std::{
    ffi::OsString,
    io::{Read, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Stdio},
    thread::{self, JoinHandle},
    time::Duration,
};

use serde::Deserialize;
use takeworks_programs::{Error as ProgramError, Group, Run, Stop, arguments, command, last_words};

use crate::{Error, Result};

/// Basic video properties read from `ffprobe`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// Raw pixel layout produced by [`Decoder`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PixelFormat {
    /// Four bytes per pixel (blue, green, red, alpha), as Apple Vision expects.
    Bgra,
    /// Three bytes per pixel (red, green, blue), as the ONNX model expects.
    Rgb24,
}

impl PixelFormat {
    fn ffmpeg_name(self) -> &'static str {
        match self {
            Self::Bgra => "bgra",
            Self::Rgb24 => "rgb24",
        }
    }

    pub(crate) fn channels(self) -> usize {
        match self {
            Self::Bgra => 4,
            Self::Rgb24 => 3,
        }
    }
}

/// Reads the display width, height, and frame rate of `source`, accounting for rotation metadata.
pub(crate) fn probe(source: &Path, stop: &Stop) -> Result<VideoInfo> {
    #[derive(Deserialize)]
    struct Output {
        #[serde(default)]
        streams: Vec<Stream>,
    }
    #[derive(Deserialize)]
    struct Stream {
        width: Option<u32>,
        height: Option<u32>,
        r_frame_rate: Option<String>,
        avg_frame_rate: Option<String>,
        #[serde(default)]
        side_data_list: Vec<SideData>,
    }
    #[derive(Deserialize)]
    struct SideData {
        rotation: Option<f64>,
    }

    let fields = "stream=width,height,r_frame_rate,avg_frame_rate:stream_side_data=rotation";
    let words = arguments!["-v", "error", "-select_streams", "v:0", "-show_entries", fields, "-of", "json", source];
    let printed = Run::new("ffprobe", words).patience(Duration::from_secs(60)).wait(stop)?;
    let parsed: Output = serde_json::from_slice(&printed.output).map_err(|_| Error::NoVideo)?;
    let stream = parsed.streams.first().ok_or(Error::NoVideo)?;
    let (Some(width), Some(height)) = (stream.width, stream.height) else {
        return Err(Error::NoVideo);
    };
    if width == 0 || height == 0 {
        return Err(Error::NoVideo);
    }
    let rotated = stream.side_data_list.iter().filter_map(|s| s.rotation).any(|deg| deg.abs() % 180.0 == 90.0);
    let (width, height) = if rotated { (height, width) } else { (width, height) };
    let fps = stream
        .avg_frame_rate
        .as_deref()
        .and_then(parse_rate)
        .or_else(|| stream.r_frame_rate.as_deref().and_then(parse_rate))
        .unwrap_or(30.0);
    Ok(VideoInfo { width, height, fps })
}

fn parse_rate(text: &str) -> Option<f64> {
    let (num, den) = text.split_once('/')?;
    let (num, den) = (num.parse::<f64>().ok()?, den.parse::<f64>().ok()?);
    (num > 0.0 && den > 0.0).then_some(num / den)
}

/// Scales `(width, height)` so the longest side is at most `longest` and both sides are even.
pub(crate) fn fit_even((width, height): (u32, u32), longest: u32) -> (u32, u32) {
    let max_side = width.max(height).max(1);
    let scale = if max_side > longest { f64::from(longest) / f64::from(max_side) } else { 1.0 };
    let even = |side: u32| (((f64::from(side) * scale).round() as u32) / 2 * 2).max(2);
    (even(width), even(height))
}

/// A child process whose process group is terminated immediately on drop.
#[derive(Debug)]
pub(crate) struct Running {
    child: Child,
    group: Option<Group>,
}

impl Running {
    pub(crate) fn new(child: Child) -> Self {
        Self { group: Some(Group::new(Some(child.id()))), child }
    }

    pub(crate) fn wait(mut self) -> std::io::Result<bool> {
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

pub(crate) fn spawn(program: &Path, words: Vec<OsString>, input: Stdio, output: Stdio, errors: Stdio) -> Result<Child> {
    let child = command(program).args(words).stdin(input).stdout(output).stderr(errors).spawn();
    child.map_err(|reason| {
        let name = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        ProgramError::NotStarted { program: name, reason }.into()
    })
}

/// Streams raw frames from a video file.
pub(crate) struct Decoder {
    output: ChildStdout,
    frame_bytes: usize,
    _child: Running,
}

impl Decoder {
    pub(crate) fn open(
        source: &Path,
        range: Option<(f64, f64)>,
        (width, height): (u32, u32),
        fps: u32,
        format: PixelFormat,
    ) -> Result<Self> {
        let mut words = arguments!["-hide_banner", "-v", "error"];
        if let Some((from, seconds)) = range {
            words.extend(arguments!["-ss", format!("{from:.3}"), "-t", format!("{seconds:.3}")]);
        }
        let filter = format!("fps={fps},scale={width}:{height},setsar=1");
        words.extend(arguments![
            "-i",
            source,
            "-an",
            "-vf",
            filter,
            "-f",
            "rawvideo",
            "-pix_fmt",
            format.ffmpeg_name(),
            "-"
        ]);
        let mut child = spawn(Path::new("ffmpeg"), words, Stdio::null(), Stdio::piped(), Stdio::null())?;
        let output = child.stdout.take().ok_or(Error::NoVideo)?;
        let frame_bytes = (width as usize) * (height as usize) * format.channels();
        Ok(Self { output, frame_bytes, _child: Running::new(child) })
    }

    /// Reads the next raw frame into `buffer`, returning `false` at end of stream.
    pub(crate) fn next_frame(&mut self, buffer: &mut Vec<u8>) -> Result<bool> {
        buffer.resize(self.frame_bytes, 0);
        let mut filled = 0;
        while filled < self.frame_bytes {
            let read = self.output.read(&mut buffer[filled..])?;
            if read == 0 {
                return Ok(false);
            }
            filled += read;
        }
        Ok(true)
    }
}

/// Encodes raw 8-bit grayscale mask frames into an H.264 `yuv420p` BT.709 MP4 video.
pub(crate) struct Encoder {
    input: ChildStdin,
    child: Running,
    errors: JoinHandle<String>,
}

impl Encoder {
    pub(crate) fn start(target: &Path, (width, height): (u32, u32), fps: u32) -> Result<Self> {
        let mut words = arguments![
            "-hide_banner",
            "-v",
            "error",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-s",
            format!("{width}x{height}"),
            "-r",
            fps.to_string(),
            "-i",
            "-",
            "-vf",
            "scale=in_range=full:out_range=tv:out_color_matrix=bt709,format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "fast",
            "-crf",
            "18",
            "-g",
            "15",
            "-pix_fmt",
            "yuv420p",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
            "-movflags",
            "+faststart"
        ];
        words.push(target.into());
        let mut child = spawn(Path::new("ffmpeg"), words, Stdio::piped(), Stdio::null(), Stdio::piped())?;
        let mut stderr = child.stderr.take();
        let errors = thread::spawn(move || {
            let mut text = String::new();
            if let Some(pipe) = stderr.as_mut() {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        });
        let input = child.stdin.take().ok_or(Error::NoVideo)?;
        Ok(Self { input, child: Running::new(child), errors })
    }

    pub(crate) fn write_frame(&mut self, gray: &[u8]) -> Result<()> {
        self.input.write_all(gray)?;
        Ok(())
    }

    pub(crate) fn finish(self) -> Result<()> {
        drop(self.input);
        let ok = self.child.wait()?;
        let errors = self.errors.join().unwrap_or_default();
        if ok {
            Ok(())
        } else {
            Err(ProgramError::Failed { program: "ffmpeg".into(), reason: last_words(&errors) }.into())
        }
    }
}
