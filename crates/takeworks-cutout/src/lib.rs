//! Turns a video clip into a grayscale person mask video, on every system.
//!
//! On macOS, when the Apple Vision helper (`speaker`) is provided, it uses Apple Vision's
//! `VNGeneratePersonSegmentationRequest` (balanced by default, or accurate when requested). On
//! other systems (or without the helper), it runs the embedded MediaPipe Selfie Segmentation
//! model (Apache-2.0) via `tract-onnx`.

mod ffmpeg;
mod mask;
mod model;
mod vision;

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use takeworks_programs::Stop;

pub use crate::model::Model;

/// Longest dimension of the mask video. Crisp after upscaling and fast to decode in the recorder.
const DEFAULT_LONGEST: u32 = 720;
/// Longest dimension used for morphological cleanup before upscaling to the mask size.
const CLEAN_LONGEST: u32 = 384;
/// Frames segmented together on CPU when using the ONNX model.
const MODEL_BATCH: usize = 8;

/// Why a person cut-out could not be created.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A helper program (`ffmpeg`, `ffprobe`) failed or was stopped.
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    /// A file could not be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The input did not contain a readable video stream.
    #[error("the file has no readable video")]
    NoVideo,
    /// The macOS Apple Vision helper failed.
    #[error("Apple Vision segmentation failed: {0}")]
    Vision(String),
    /// The embedded ONNX segmentation model failed.
    #[error("the person segmentation model failed: {0}")]
    Model(String),
}

/// Result type for this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// How to build the person mask video.
#[derive(Debug, Clone)]
pub struct Options {
    /// Optional `(start_seconds, duration_seconds)` slice of the input video.
    pub range: Option<(f64, f64)>,
    /// Output frame rate (defaults to 30).
    pub fps: u32,
    /// Maximum width or height of the mask video (defaults to 720).
    pub longest: u32,
    /// Use Apple Vision's accurate quality instead of balanced (slower, finer hair/finger detail).
    pub accurate: bool,
    /// Path to the macOS Apple Vision helper (`speaker`). When `None`, uses the embedded ONNX model.
    pub finder: Option<PathBuf>,
}

impl Default for Options {
    fn default() -> Self {
        Self { range: None, fps: 30, longest: DEFAULT_LONGEST, accurate: false, finder: None }
    }
}

/// Result of person segmentation for a clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Cutout {
    /// Whether a person was found. When `false`, no mask file is kept at `target`.
    pub has_person: bool,
    /// Width of the mask video in pixels (`0` when `has_person` is `false`).
    pub width: u32,
    /// Height of the mask video in pixels (`0` when `has_person` is `false`).
    pub height: u32,
    /// Number of frames processed.
    pub frames: u32,
    /// Median fraction of the frame covered by the person (`0.0..=1.0`).
    pub coverage: f32,
    /// Median normalized top edge of the person (`0.0..=1.0`).
    pub head_y: f32,
    /// Median normalized horizontal center of the person (`0.0..=1.0`).
    pub center_x: f32,
    /// Median normalized bounding box `[left, top, width, height]` of the person.
    pub bbox: [f32; 4],
    /// Which backend produced the masks (`"vision"` or `"model"`).
    pub backend: String,
}

/// Segments the person in `source` and writes a grayscale H.264 `yuv420p` mask video to `target`.
///
/// If nobody is in the clip, `target` is removed/not created and [`Cutout::has_person`] is `false`.
/// Stops promptly when `stop` is triggered, cleaning up child processes and any partial output.
pub fn cut_out(source: &Path, target: &Path, options: &Options, stop: &Stop) -> Result<Cutout> {
    stop.check()?;
    let info = ffmpeg::probe(source, stop)?;
    let fps = if options.fps > 0 { options.fps } else { info.fps.round().clamp(1.0, 60.0) as u32 };
    let size = ffmpeg::fit_even((info.width, info.height), options.longest.max(64));

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_path(target);
    let _cleanup = TempGuard(temp.clone());

    let (metrics, backend) = match options.finder.as_deref().filter(|path| cfg!(target_os = "macos") && path.is_file())
    {
        Some(program) => {
            (run_vision(source, &temp, options.range, size, fps, options.accurate, program, stop)?, "vision")
        }
        None => (run_model(source, &temp, options.range, size, fps, stop)?, "model"),
    };

    let summary = mask::summarize(&metrics);
    let frames = metrics.len() as u32;
    if !summary.has_person {
        let _ = fs::remove_file(target);
        return Ok(Cutout {
            has_person: false,
            width: 0,
            height: 0,
            frames,
            coverage: 0.0,
            head_y: 0.0,
            center_x: 0.5,
            bbox: [0.0; 4],
            backend: backend.to_owned(),
        });
    }

    fs::rename(&temp, target)?;
    Ok(Cutout {
        has_person: true,
        width: size.0,
        height: size.1,
        frames,
        coverage: summary.coverage,
        head_y: summary.head_y,
        center_x: summary.center_x,
        bbox: summary.bbox,
        backend: backend.to_owned(),
    })
}

#[allow(clippy::too_many_arguments, reason = "internal helper")]
fn run_vision(
    source: &Path,
    temp: &Path,
    range: Option<(f64, f64)>,
    size: (u32, u32),
    fps: u32,
    accurate: bool,
    program: &Path,
    stop: &Stop,
) -> Result<Vec<mask::FrameMetrics>> {
    // Balanced Vision works at ~384px; handing it a pre-scaled frame avoids GPU scaling overhead.
    let decode_size = if accurate { size } else { ffmpeg::fit_even(size, 512) };
    let mut decoder = ffmpeg::Decoder::open(source, range, decode_size, fps, ffmpeg::PixelFormat::Bgra)?;
    let mut vision = vision::Vision::start(program, decode_size, accurate)?;
    let mut encoder = ffmpeg::Encoder::start(temp, size, fps)?;
    let mut smoother = mask::Smoother::default();
    let work_size = ffmpeg::fit_even(size, CLEAN_LONGEST);
    let mut frame = Vec::new();
    let mut metrics = Vec::new();

    while decoder.next_frame(&mut frame)? {
        stop.check()?;
        let raw = vision.segment(&frame)?;
        let mut small = mask::resize(&raw.data, (raw.width, raw.height), work_size);
        mask::clean(&mut small, work_size);
        smoother.apply(&mut small);
        metrics.push(mask::measure(&small, work_size));
        let full = mask::resize(&small, work_size, size);
        encoder.write_frame(&full)?;
    }
    stop.check()?;
    encoder.finish()?;
    Ok(metrics)
}

fn run_model(
    source: &Path,
    temp: &Path,
    range: Option<(f64, f64)>,
    size: (u32, u32),
    fps: u32,
    stop: &Stop,
) -> Result<Vec<mask::FrameMetrics>> {
    let model = Model::new()?;
    stop.check()?;
    // Decode directly at a smaller size for model input while encoding the cleaned mask at `size`.
    let decode_size = ffmpeg::fit_even(size, 320);
    let work_size = ffmpeg::fit_even(size, 256);
    let mut decoder = ffmpeg::Decoder::open(source, range, decode_size, fps, ffmpeg::PixelFormat::Rgb24)?;
    let mut encoder = ffmpeg::Encoder::start(temp, size, fps)?;
    let mut smoother = mask::Smoother::default();
    let mut batch: Vec<Vec<u8>> = Vec::with_capacity(MODEL_BATCH);
    let mut frame = Vec::new();
    let mut metrics = Vec::new();

    loop {
        stop.check()?;
        batch.clear();
        while batch.len() < MODEL_BATCH && decoder.next_frame(&mut frame)? {
            stop.check()?;
            batch.push(std::mem::take(&mut frame));
        }
        if batch.is_empty() {
            break;
        }
        let masks = model.segment_many(&batch, decode_size)?;
        for raw in masks {
            stop.check()?;
            let mut small = mask::resize(&raw.data, (raw.width, raw.height), work_size);
            mask::clean(&mut small, work_size);
            smoother.apply(&mut small);
            metrics.push(mask::measure(&small, work_size));
            let full = mask::resize(&small, work_size, size);
            encoder.write_frame(&full)?;
        }
    }
    stop.check()?;
    encoder.finish()?;
    Ok(metrics)
}

fn temp_path(target: &Path) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    target.with_file_name(format!(".{name}.{}.part.mp4", std::process::id()))
}

struct TempGuard(PathBuf);

impl Drop for TempGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::{thread, time::Duration};

    use takeworks_programs::{Run, arguments};

    use super::*;

    #[test]
    fn model_loads_and_runs_without_error() {
        let model = Model::new().unwrap();
        let blank = vec![128_u8; 64 * 64 * 3];
        let mask = model.segment_one(&blank, (64, 64)).unwrap();
        assert_eq!((mask.width, mask.height, mask.data.len()), (256, 256, 256 * 256));
    }

    #[test]
    fn video_without_person_produces_no_mask() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("bars.mp4");
        let target = dir.path().join("mask.mp4");
        let stop = Stop::default();
        let words = arguments!["-f", "lavfi", "-i", "color=c=0x224466:s=320x180:r=10:d=1", &video];
        Run::ffmpeg(words).wait(&stop).unwrap();

        let result = cut_out(&video, &target, &Options { fps: 10, longest: 320, ..Options::default() }, &stop).unwrap();
        assert!(!result.has_person, "solid color has no person: {result:?}");
        assert!(!target.exists(), "no mask video should be kept when nobody is in the clip");
        assert_eq!(result.backend, "model");
    }

    #[test]
    fn stops_promptly_when_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("long.mp4");
        let target = dir.path().join("mask.mp4");
        let stop = Stop::default();
        let words = arguments!["-f", "lavfi", "-i", "testsrc2=s=320x180:r=15:d=8", &video];
        Run::ffmpeg(words).wait(&stop).unwrap();

        let cancel = Stop::default();
        let trigger = cancel.clone();
        let handle = thread::spawn(move || {
            thread::sleep(Duration::from_millis(80));
            trigger.stop();
        });
        let err =
            cut_out(&video, &target, &Options { fps: 15, longest: 320, ..Options::default() }, &cancel).unwrap_err();
        handle.join().unwrap();
        assert!(matches!(err, Error::Program(takeworks_programs::Error::Stopped)), "got {err:?}");
        assert!(!target.exists(), "partial mask should not be left behind");
    }

    #[test]
    fn encoded_mask_roundtrips_black_and_white_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("bw.mp4");
        let stop = Stop::default();
        let (w, h) = (64, 64);
        let mut frame = vec![0_u8; (w * h) as usize];
        for y in 0..h {
            for x in (w / 2)..w {
                frame[(y * w + x) as usize] = 255;
            }
        }
        let mut enc = ffmpeg::Encoder::start(&target, (w, h), 10).unwrap();
        for _ in 0..5 {
            enc.write_frame(&frame).unwrap();
        }
        enc.finish().unwrap();

        let words = arguments!["-i", &target, "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"];
        let rgb = Run::ffmpeg(words).wait(&stop).unwrap().output;
        // Left side should decode near 0, right side near 255
        let left_r = rgb[(32 * 64 + 16) * 3];
        let right_r = rgb[(32 * 64 + 48) * 3];
        assert!(left_r <= 5, "black should decode <= 5, got {left_r}");
        assert!(right_r >= 250, "white should decode >= 250, got {right_r}");
    }
}
