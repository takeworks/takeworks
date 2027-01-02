//! Pre-publish redaction helpers via `ffmpeg`: spoken-word audio bleep/mute and feathered face blur.

use std::{fmt::Write, fs, path::Path, process, time::Duration};

use serde::{Deserialize, Serialize};
use takeworks_faces::{Area, Finder, Look};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};

use crate::{Error, Result, Size};

/// Short fade ramp at bleep edges to prevent audible clicks (10 ms).
const BLEEP_FADE_SECONDS: f64 = 0.010;
/// Gentle 1 kHz sine tone frequency for bleeps.
const BLEEP_FREQ_HZ: f64 = 1000.0;
/// Peak amplitude of the 1 kHz bleep tone (~ -15 dBFS, clearly audible without clipping).
const BLEEP_AMPLITUDE: f64 = 0.18;
/// Filter expression length above which we pass a filter script file to `ffmpeg`.
const LONG_FILTER: usize = 6000;
/// Face detection sample rate (frames per second) for video clips.
const FACE_SAMPLE_RATE: u32 = 2;
/// Margin added around each detected face box (25% on each side) to cover forehead and chin.
const FACE_PADDING: f64 = 0.25;

/// How an audio redaction span is rendered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BleepKind {
    /// Replace audio with a gentle 1 kHz tone with short fade edges.
    #[default]
    Tone,
    /// Clean mute with short fade edges.
    Mute,
}

/// One audio redaction span in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BleepSpan {
    /// Start timestamp in seconds.
    pub start: f64,
    /// End timestamp in seconds.
    pub end: f64,
    /// Tone or mute.
    pub kind: BleepKind,
}

/// Builds an `ffmpeg` `aeval` audio filter expression that replaces each [`BleepSpan`] with a
/// gentle 1 kHz tone or clean mute using smooth 10 ms fade ramps, keeping exact duration and sync.
pub fn bleep_filter(spans: &[BleepSpan]) -> Option<String> {
    let valid: Vec<BleepSpan> = spans
        .iter()
        .copied()
        .filter(|s| s.start.is_finite() && s.end.is_finite() && s.end > s.start && s.end > 0.0)
        .map(|s| BleepSpan { start: s.start.max(0.0), end: s.end, kind: s.kind })
        .collect();
    if valid.is_empty() {
        return None;
    }

    let env = |span: BleepSpan| {
        let dur = span.end - span.start;
        let fade = BLEEP_FADE_SECONDS.min(dur / 3.0).max(0.001);
        format!("clip(min((t-{:.5})/{fade:.5},({:.5}-t)/{fade:.5}),0,1)", span.start, span.end)
    };

    let duck_terms: Vec<String> = valid.iter().copied().map(env).collect();
    let duck = format!("clip({},0,1)", duck_terms.join("+"));

    let tone_terms: Vec<String> = valid.iter().copied().filter(|s| s.kind == BleepKind::Tone).map(env).collect();
    let tone = if tone_terms.is_empty() {
        String::new()
    } else {
        format!("+{BLEEP_AMPLITUDE:.3}*sin(2*PI*{BLEEP_FREQ_HZ:.1}*t)*clip({},0,1)", tone_terms.join("+"))
    };

    let left = format!("val(0)*(1-{duck}){tone}");
    let right = format!("val(1)*(1-{duck}){tone}");
    Some(format!("aeval=exprs='{left}|{right}':c=same"))
}

/// Applies spoken-word bleeps/mutes to a 48 kHz stereo WAV file via `ffmpeg`, writing atomically
/// to `target` without shifting duration or sample count.
pub fn bleep_audio(source: &Path, target: &Path, spans: &[BleepSpan], stop: &Stop) -> Result<()> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let Some(filter) = bleep_filter(spans) else {
        let tmp = target.with_extension(format!("{}.part.wav", process::id()));
        fs::copy(source, &tmp)?;
        fs::rename(&tmp, target)?;
        return Ok(());
    };

    let tmp = target.with_extension(format!("{}.part.wav", process::id()));
    let script = target.with_extension(format!("{}.af.txt", process::id()));
    let mut words = arguments!["-i", source];
    if filter.len() > LONG_FILTER {
        fs::write(&script, &filter)?;
        words.extend(arguments!["-/af", &script]);
    } else {
        words.extend(arguments!["-af", filter]);
    }
    words.extend(arguments!["-c:a", "pcm_s16le", "-ar", "48000", "-ac", "2", &tmp]);

    let done = Run::ffmpeg(words).patience(Duration::from_secs(300)).wait(stop);
    let _ = fs::remove_file(&script);
    if let Err(e) = done {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    fs::rename(&tmp, target)?;
    Ok(())
}

/// Which detected faces should be blurred.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BlurMode {
    /// Blur every detected face.
    All,
    /// Keep the primary/largest speaker face sharp and blur bystanders.
    Others,
}

/// One rectangular face blur region active over `[start_frame, end_frame)` in clip/shot frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BlurBox {
    /// First active frame (inclusive).
    pub start_frame: u32,
    /// Frame after the last active frame (exclusive).
    pub end_frame: u32,
    /// Left edge in source video pixels (even).
    pub x: u32,
    /// Top edge in source video pixels (even).
    pub y: u32,
    /// Box width in source video pixels (even, >= 8).
    pub width: u32,
    /// Box height in source video pixels (even, >= 8).
    pub height: u32,
    /// Blur intensity from 0.1 to 1.0.
    pub strength: f64,
}

impl BlurBox {
    /// Re-bases this blur box onto a sub-slice `[start .. start + length)` of a shot.
    pub(crate) fn slice(&self, start: i64, length: u32) -> Option<Self> {
        let slice_start = start.max(0) as u32;
        let slice_end = slice_start.saturating_add(length);
        let a = self.start_frame.max(slice_start);
        let b = self.end_frame.min(slice_end);
        (a < b).then_some(Self { start_frame: a - slice_start, end_frame: b - slice_start, ..*self })
    }
}

/// Converts raw `takeworks-faces` detections into padded, coalesced [`BlurBox`] spans.
pub fn select_face_boxes(
    looks: &[Look],
    video_size: Size,
    fps: u32,
    sample_rate: u32,
    mode: BlurMode,
    strength: f64,
    file_range: Option<(u32, u32)>,
) -> Vec<BlurBox> {
    if looks.is_empty() || video_size.width < 8 || video_size.height < 8 {
        return Vec::new();
    }
    let strength = if strength.is_finite() { strength.clamp(0.1, 1.0) } else { 0.6 };
    let step_frames = (fps / sample_rate.max(1)).max(1);
    let mut primary_prev: Option<Area> = None;
    let mut raw: Vec<BlurBox> = Vec::new();

    for (second, faces) in looks {
        if faces.is_empty() {
            continue;
        }
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "timestamp in frames")]
        let base_start = (second.max(0.0) * f64::from(fps)).round() as u32;
        let base_end = base_start.saturating_add(step_frames);
        let (start_frame, end_frame) = match file_range {
            Some((from, until)) => {
                let a = base_start.max(from);
                let b = base_end.min(until);
                if a >= b {
                    continue;
                }
                (a, b)
            }
            None => (base_start, base_end),
        };

        let primary_idx = match mode {
            BlurMode::All => None,
            BlurMode::Others => {
                let idx = choose_primary_face(faces, primary_prev);
                primary_prev = Some(faces[idx]);
                Some(idx)
            }
        };

        for (i, &face) in faces.iter().enumerate() {
            if primary_idx == Some(i) {
                continue;
            }
            if let Some((x, y, width, height)) = pad_and_clamp(face, video_size) {
                raw.push(BlurBox { start_frame, end_frame, x, y, width, height, strength });
            }
        }
    }

    coalesce_boxes(raw)
}

/// Detects faces in `file` via `takeworks-faces` and returns [`BlurBox`] spans in source-file frames.
pub fn detect_face_blurs(
    file: &Path,
    size: Size,
    is_photo: bool,
    file_range: Option<(u32, u32)>,
    mode: BlurMode,
    strength: f64,
    stop: &Stop,
) -> Result<Vec<BlurBox>> {
    let finder = match Finder::new() {
        Ok(finder) => finder,
        Err(e) => {
            takeworks_video::diagnostic!("face blur model unavailable: {e}");
            return Ok(Vec::new());
        }
    };
    let span = if is_photo {
        (0.0, 1.0)
    } else if let Some((from, until)) = file_range {
        let a = f64::from(from) / 30.0;
        let b = (f64::from(until) / 30.0).max(a + 0.5);
        (a, b)
    } else {
        (0.0, f64::INFINITY)
    };
    let rate = if is_photo { 1 } else { FACE_SAMPLE_RATE };
    let looks = match finder.look_between(file, (size.width.max(1), size.height.max(1)), rate, span, stop) {
        Ok(looks) => looks,
        Err(takeworks_faces::Error::Program(ProgramError::Stopped)) => return Err(ProgramError::Stopped.into()),
        Err(takeworks_faces::Error::Program(e)) => return Err(Error::Program(e)),
        Err(e) => {
            takeworks_video::diagnostic!("face blur detection failed: {e}");
            return Ok(Vec::new());
        }
    };
    if is_photo {
        let effective_range = file_range.or(Some((0, u32::MAX / 2)));
        let boxes = select_face_boxes(&looks, size, 30, 1, mode, strength, None);
        let (start, end) = effective_range.unwrap_or((0, u32::MAX / 2));
        return Ok(boxes.into_iter().map(|b| BlurBox { start_frame: start, end_frame: end, ..b }).collect());
    }
    Ok(select_face_boxes(&looks, size, 30, rate, mode, strength, file_range))
}

/// Builds a feathered boxblur FFmpeg filtergraph chain for `blurs` (shot-local frame indices).
/// Returns an empty string when `blurs` is empty.
pub fn face_blur_filter(blurs: &[BlurBox], prefix: &str) -> String {
    if blurs.is_empty() {
        return String::new();
    }
    let mut graph = String::new();
    for (i, box_) in blurs.iter().enumerate() {
        if box_.width < 8 || box_.height < 8 || box_.end_frame <= box_.start_frame {
            continue;
        }
        let min_side = box_.width.min(box_.height);
        let max_luma = (min_side / 2).saturating_sub(1).max(1);
        let max_chroma = (min_side / 4).saturating_sub(1).max(1);
        let strength = box_.strength.clamp(0.1, 1.0);
        #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "blur radius in pixels")]
        let desired = (f64::from(min_side) * (0.08 + 0.16 * strength)).round() as u32;
        let luma_r = desired.clamp(2, max_luma);
        let chroma_r = (luma_r / 2).clamp(1, max_chroma);
        let feather = (f64::from(min_side) * 0.16).max(2.0);
        let last = box_.end_frame - 1;

        if !graph.is_empty() {
            graph.push(',');
        }
        let _ = write!(
            graph,
            "split[{prefix}m{i}][{prefix}c{i}];\
             [{prefix}c{i}]crop={w}:{h}:{x}:{y},boxblur=luma_radius={luma_r}:luma_power=2:chroma_radius={chroma_r}:chroma_power=2,format=yuv444p[{prefix}b{i}];\
             color=black:s={w}x{h}:r=30,format=gray,trim=end_frame=1,geq=lum='255*clip(min(min(X,W-1-X),min(Y,H-1-Y))/{feather:.2},0,1)',loop=loop=-1:size=1:start=0,settb=1/30,setpts=N[{prefix}k{i}];\
             [{prefix}b{i}][{prefix}k{i}]alphamerge[{prefix}f{i}];\
             [{prefix}m{i}][{prefix}f{i}]overlay=x={x}:y={y}:format=yuv420:enable='between(n,{start},{last})'",
            w = box_.width,
            h = box_.height,
            x = box_.x,
            y = box_.y,
            start = box_.start_frame,
        );
    }
    graph
}

/// Chooses the primary speaker face index (largest area, with mild temporal continuity bias).
fn choose_primary_face(faces: &[Area], prev: Option<Area>) -> usize {
    faces
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            let score = |face: &Area| {
                let area = face[2].max(0.0) * face[3].max(0.0);
                let bonus = prev.map_or(1.0, |p| 1.0 + 0.35 * iou(face, &p));
                area * bonus
            };
            score(a).total_cmp(&score(b))
        })
        .map_or(0, |(idx, _)| idx)
}

fn iou(a: &Area, b: &Area) -> f64 {
    let x1 = a[0].max(b[0]);
    let y1 = a[1].max(b[1]);
    let x2 = (a[0] + a[2]).min(b[0] + b[2]);
    let y2 = (a[1] + a[3]).min(b[1] + b[3]);
    let inter = (x2 - x1).max(0.0) * (y2 - y1).max(0.0);
    let union = a[2].max(0.0) * a[3].max(0.0) + b[2].max(0.0) * b[3].max(0.0) - inter;
    if union <= 0.0 { 0.0 } else { (inter / union).clamp(0.0, 1.0) }
}

/// Pads a face area and clamps to even pixel coordinates within `size` (minimum 8x8).
fn pad_and_clamp([x, y, w, h]: Area, size: Size) -> Option<(u32, u32, u32, u32)> {
    if w <= 0.0 || h <= 0.0 {
        return None;
    }
    let pad_x = w * FACE_PADDING;
    let pad_y = h * FACE_PADDING;
    let left = (x - pad_x).clamp(0.0, f64::from(size.width.saturating_sub(8)));
    let top = (y - pad_y).clamp(0.0, f64::from(size.height.saturating_sub(8)));
    let right = (x + w + pad_x).clamp(left + 8.0, f64::from(size.width));
    let bottom = (y + h + pad_y).clamp(top + 8.0, f64::from(size.height));

    let even_down = |v: f64| ((v.max(0.0) as u32) / 2) * 2;
    let x = even_down(left).min(size.width.saturating_sub(8));
    let y = even_down(top).min(size.height.saturating_sub(8));
    let width = even_down(right - f64::from(x)).max(8).min(size.width - x);
    let height = even_down(bottom - f64::from(y)).max(8).min(size.height - y);
    let width = (width / 2) * 2;
    let height = (height / 2) * 2;
    (width >= 8 && height >= 8).then_some((x, y, width, height))
}

/// Coalesces consecutive blur boxes with nearly identical geometry so filtergraphs stay compact.
fn coalesce_boxes(boxes: Vec<BlurBox>) -> Vec<BlurBox> {
    let mut merged: Vec<BlurBox> = Vec::new();
    for b in boxes {
        let matched = merged.iter_mut().rev().take(6).find(|prev| {
            prev.end_frame == b.start_frame
                && prev.x.abs_diff(b.x) <= 6
                && prev.y.abs_diff(b.y) <= 6
                && prev.width.abs_diff(b.width) <= 8
                && prev.height.abs_diff(b.height) <= 8
        });
        if let Some(prev) = matched {
            prev.end_frame = b.end_frame;
        } else {
            merged.push(b);
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use takeworks_sound::Wav;

    use super::*;

    #[test]
    fn bleep_audio_applies_1khz_tone_and_clean_mute_without_shifting_duration_or_clicking() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let src = dir.path().join("speech.wav");
        let dst = dir.path().join("bleeped.wav");

        // 3 seconds of 300 Hz signal at 0.35 amplitude (clearly distinct from 1000 Hz bleep tone).
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='0.35*sin(2*PI*300*t)':s=48000:d=3",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            &src
        ])
        .wait(&stop)
        .unwrap();

        let spans = vec![
            BleepSpan { start: 0.5, end: 1.0, kind: BleepKind::Tone },
            BleepSpan { start: 1.8, end: 2.3, kind: BleepKind::Mute },
        ];
        bleep_audio(&src, &dst, &spans, &stop).unwrap();

        let orig = Wav::read(&src).unwrap();
        let out = Wav::read(&dst).unwrap();
        assert_eq!(out.samples.len(), orig.samples.len(), "bleep must preserve exact sample count");

        // Helper: left channel slice in seconds.
        let left: Vec<i16> = out.samples.iter().step_by(2).copied().collect();
        let rms = |a: f64, b: f64| {
            let s = &left[(a * 48_000.0) as usize..(b * 48_000.0) as usize];
            let sum: f64 = s.iter().map(|v| (f64::from(*v) / 32768.0).powi(2)).sum();
            (sum / s.len() as f64).sqrt()
        };
        let zero_crossings_hz = |a: f64, b: f64| {
            let s = &left[(a * 48_000.0) as usize..(b * 48_000.0) as usize];
            s.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as f64 / (b - a)
        };

        // Untouched segment (0.1..0.4 s) stays 300 Hz.
        assert!((zero_crossings_hz(0.1, 0.4) - 300.0).abs() < 20.0);
        // Tone bleep segment (0.6..0.9 s) is a 1000 Hz tone with gentle level.
        let tone_hz = zero_crossings_hz(0.6, 0.9);
        assert!((tone_hz - 1000.0).abs() < 25.0, "expected ~1000 Hz bleep tone, got {tone_hz}");
        assert!(rms(0.6, 0.9) > 0.08 && rms(0.6, 0.9) < 0.25);
        // Mute segment (1.9..2.2 s) is silent.
        assert!(rms(1.9, 2.2) < 0.001, "expected clean mute, got rms {}", rms(1.9, 2.2));
        // Trailing segment (2.5..2.8 s) stays 300 Hz.
        assert!((zero_crossings_hz(2.5, 2.8) - 300.0).abs() < 20.0);
    }

    #[test]
    fn select_face_boxes_supports_all_and_others_modes_and_coalesces() {
        let size = Size { width: 1080, height: 1920 };
        let speaker = [300.0, 400.0, 220.0, 220.0];
        let bystander = [720.0, 500.0, 100.0, 100.0];
        let looks = vec![(0.0, vec![speaker, bystander]), (0.5, vec![speaker, bystander]), (1.0, vec![speaker])];

        let all = select_face_boxes(&looks, size, 30, 2, BlurMode::All, 0.7, None);
        // Speaker spans 0..45 (coalesced), bystander spans 0..30 (coalesced).
        assert_eq!(all.len(), 2, "{all:?}");

        let others = select_face_boxes(&looks, size, 30, 2, BlurMode::Others, 0.7, None);
        // Only the bystander is blurred; speaker stays sharp everywhere!
        assert_eq!(others.len(), 1, "{others:?}");
        assert_eq!((others[0].start_frame, others[0].end_frame), (0, 30));
        assert!(others[0].x > 650, "expected bystander box, got {:?}", others[0]);
    }

    #[test]
    fn face_blur_filter_renders_clean_feathered_blur_in_ffmpeg() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let src = dir.path().join("checker.mp4");
        let blurred = dir.path().join("blurred.mp4");

        // Sharp alternating stripes so blurring dramatically reduces local pixel variance in the target region.
        let pattern = "color=black:s=320x180:r=30,format=yuv420p,geq=lum='if(mod(floor(X/4),2),220,40)':cb=128:cr=128";
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            pattern,
            "-frames:v",
            "30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "10",
            &src
        ])
        .wait(&stop)
        .unwrap();

        let boxes =
            vec![BlurBox { start_frame: 0, end_frame: 15, x: 100, y: 40, width: 100, height: 100, strength: 0.8 }];
        let vf = face_blur_filter(&boxes, "fb");
        assert!(!vf.is_empty());

        Run::ffmpeg(arguments![
            "-i",
            &src,
            "-vf",
            vf,
            "-frames:v",
            "30",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "10",
            &blurred
        ])
        .wait(&stop)
        .unwrap();

        // Measure local horizontal contrast inside the blurred box at frame 5 (active) vs frame 20 (inactive).
        let raw = dir.path().join("y.raw");
        Run::ffmpeg(arguments!["-i", &blurred, "-vf", "extractplanes=y", "-f", "rawvideo", &raw]).wait(&stop).unwrap();
        let y_bytes = fs::read(&raw).unwrap();
        let frame_size = 320 * 180;
        let contrast = |frame_idx: usize, x0: usize, y0: usize| -> f64 {
            let f = &y_bytes[frame_idx * frame_size..(frame_idx + 1) * frame_size];
            let mut diff_sum = 0_u64;
            let mut count = 0_u64;
            for y in y0..y0 + 40 {
                for x in x0..x0 + 40 {
                    let a = i32::from(f[y * 320 + x]);
                    let b = i32::from(f[y * 320 + x + 4]);
                    diff_sum += (a - b).unsigned_abs() as u64;
                    count += 1;
                }
            }
            diff_sum as f64 / count as f64
        };

        let inside_blurred = contrast(5, 130, 70);
        let outside_sharp = contrast(5, 10, 70);
        let after_blur_ends = contrast(20, 130, 70);
        assert!(inside_blurred < 25.0, "blurred box should be smooth, contrast={inside_blurred}");
        assert!(outside_sharp > 120.0, "region outside box must stay sharp, contrast={outside_sharp}");
        assert!(after_blur_ends > 120.0, "region after blur end_frame must be sharp again, contrast={after_blur_ends}");
    }
}
