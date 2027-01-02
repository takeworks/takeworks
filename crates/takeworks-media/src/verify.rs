//! Automated post-export MP4 quality verification.
//!
//! Inspects a rendered video via `ffprobe` and a single `ffmpeg` analysis pass (`ebur128`,
//! `blackdetect`, `freezedetect`) and returns a structured, JSON-serializable [`VerifyReport`].

use std::{fs, path::Path, sync::LazyLock, time::Duration};

use regex::Regex;
use serde::{Deserialize, Serialize};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};

use crate::{Error, Result};

/// Thresholds for [`verify_video`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VerifyOptions {
    /// Target integrated loudness in LUFS (default: `-14.0`).
    pub target_lufs: f64,
    /// Allowed deviation from `target_lufs` in LU (default: `3.0`).
    pub lufs_tolerance: f64,
    /// Maximum allowed true peak in dBTP before flagging clipping (default: `-1.0`).
    pub max_true_peak_dbtp: f64,
    /// Maximum allowed `|video_duration - audio_duration|` in seconds (default: `0.25`).
    pub max_av_drift_seconds: f64,
    /// Maximum allowed black-frame duration ratio before warning (default: `0.15`).
    pub max_black_ratio: f64,
    /// Maximum allowed frozen-frame duration ratio before warning (default: `0.30`).
    pub max_freeze_ratio: f64,
    /// Minimum contiguous black duration to detect, in seconds (default: `0.3`).
    pub black_min_duration: f64,
    /// Minimum contiguous frozen duration to detect, in seconds (default: `2.0`).
    pub freeze_min_duration: f64,
    /// Whether a missing audio stream fails verification instead of emitting a warning.
    pub require_audio: bool,
}

impl Default for VerifyOptions {
    fn default() -> Self {
        Self {
            target_lufs: -14.0,
            lufs_tolerance: 3.0,
            max_true_peak_dbtp: -1.0,
            max_av_drift_seconds: 0.25,
            max_black_ratio: 0.15,
            max_freeze_ratio: 0.30,
            black_min_duration: 0.3,
            freeze_min_duration: 2.0,
            require_audio: false,
        }
    }
}

/// Overall or per-check verification outcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VerifyStatus {
    /// Passed with no issues.
    Pass,
    /// Passed with warnings worth reviewing.
    Warn,
    /// Failed a required check.
    Fail,
}

/// Classification of integrated audio loudness relative to target tolerance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoudnessStatus {
    /// Within target tolerance.
    Ok,
    /// Effectively silent (loudness target skipped cleanly).
    Silent,
    /// Below `target_lufs - lufs_tolerance`.
    TooQuiet,
    /// Above `target_lufs + lufs_tolerance`.
    TooLoud,
}

/// Stream presence, resolution, frame rate, and A/V sync metadata.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StreamInfo {
    /// Whether a video stream is present.
    pub has_video: bool,
    /// Whether an audio stream is present.
    pub has_audio: bool,
    /// Video codec name (e.g. `h264`).
    pub video_codec: Option<String>,
    /// Audio codec name (e.g. `aac`).
    pub audio_codec: Option<String>,
    /// Video width in pixels.
    pub width: Option<u32>,
    /// Video height in pixels.
    pub height: Option<u32>,
    /// Video frame rate in frames per second.
    pub fps: Option<f64>,
    /// Overall container duration in seconds.
    pub duration: f64,
    /// Video stream duration in seconds.
    pub video_duration: Option<f64>,
    /// Audio stream duration in seconds.
    pub audio_duration: Option<f64>,
    /// Absolute difference `|video_duration - audio_duration|` in seconds.
    pub av_drift_seconds: Option<f64>,
}

/// Audio loudness and true-peak measurements from `ebur128`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioLoudness {
    /// Integrated loudness in LUFS, or `None` when the audio track is silence-only.
    pub integrated_lufs: Option<f64>,
    /// Maximum true peak in dBTP, or `None` when `-inf` (digital silence).
    pub true_peak_dbtp: Option<f64>,
    /// True when the audio track contains only silence.
    pub is_silence: bool,
    /// True when true peak exceeds `max_true_peak_dbtp`.
    pub clipping: bool,
    /// Loudness status relative to `target_lufs` +/- `lufs_tolerance`.
    pub loudness_status: LoudnessStatus,
}

/// A detected interval in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TimeSpan {
    /// Start timestamp in seconds.
    pub start: f64,
    /// End timestamp in seconds.
    pub end: f64,
    /// Duration in seconds.
    pub duration: f64,
}

/// Visual health metrics from `blackdetect` and `freezedetect`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct VisualHealth {
    /// Detected black-frame intervals.
    pub black_spans: Vec<TimeSpan>,
    /// Detected frozen-frame intervals.
    pub freeze_spans: Vec<TimeSpan>,
    /// Fraction of video duration covered by black frames (`0.0..=1.0`).
    pub black_ratio: f64,
    /// Fraction of video duration covered by frozen frames (`0.0..=1.0`).
    pub freeze_ratio: f64,
}

/// One individual quality check result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyCheck {
    /// Machine-readable check identifier.
    pub name: String,
    /// Outcome of this check.
    pub status: VerifyStatus,
    /// Human-readable summary.
    pub message: String,
}

/// Complete post-export MP4 quality report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyReport {
    /// True when no check has [`VerifyStatus::Fail`].
    pub ok: bool,
    /// Worst status across all checks.
    pub status: VerifyStatus,
    /// File size in bytes.
    pub bytes: u64,
    /// File size in megabytes, rounded to 0.1 MB.
    pub mb: f64,
    /// Stream metadata and A/V sync.
    pub streams: StreamInfo,
    /// Audio loudness analysis, present when an audio stream exists.
    pub audio: Option<AudioLoudness>,
    /// Visual black/frozen frame analysis.
    pub visual: VisualHealth,
    /// Individual check outcomes.
    pub checks: Vec<VerifyCheck>,
    /// Concise warning messages suitable for display or agent review.
    pub warnings: Vec<String>,
    /// Concise failure messages.
    pub errors: Vec<String>,
}

/// Inspects a rendered media file and returns a structured [`VerifyReport`].
pub fn verify_video(file: &Path, options: &VerifyOptions, stop: &Stop) -> Result<VerifyReport> {
    let bytes = fs::metadata(file)?.len();
    #[expect(clippy::cast_precision_loss, reason = "file size in MB")]
    let mb = round_to(bytes as f64 / 1e6, 1);

    let streams = probe_streams(file, stop)?;
    let duration = streams
        .video_duration
        .or((streams.duration > 0.0).then_some(streams.duration))
        .or(streams.audio_duration)
        .unwrap_or(0.0);

    let (audio, visual) = if streams.has_video || streams.has_audio {
        analyze_streams(file, &streams, duration, options, stop)?
    } else {
        (None, VisualHealth::default())
    };

    Ok(build_report(bytes, mb, streams, audio, visual, options))
}

#[derive(Debug, Deserialize)]
struct ProbeJson {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    format: ProbeFormat,
}

#[derive(Debug, Default, Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    avg_frame_rate: Option<String>,
    r_frame_rate: Option<String>,
    duration: Option<String>,
}

fn probe_streams(file: &Path, stop: &Stop) -> Result<StreamInfo> {
    let words = arguments!["-v", "error", "-print_format", "json", "-show_format", "-show_streams", file];
    let printed = match Run::new("ffprobe", words).patience(Duration::from_secs(60)).wait(stop) {
        Ok(printed) => printed.output,
        Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
        Err(ProgramError::Failed { .. }) => return Err(Error::NoPicture),
        Err(e) => return Err(e.into()),
    };
    let parsed: ProbeJson = serde_json::from_slice(&printed)?;
    let format_duration = parse_opt_f64(parsed.format.duration.as_deref()).unwrap_or(0.0);
    let video = parsed.streams.iter().find(|s| s.codec_type.as_deref() == Some("video"));
    let audio = parsed.streams.iter().find(|s| s.codec_type.as_deref() == Some("audio"));

    let video_duration = video.and_then(|s| parse_opt_f64(s.duration.as_deref()));
    let audio_duration = audio.and_then(|s| parse_opt_f64(s.duration.as_deref()));
    let av_drift_seconds = video_duration.zip(audio_duration).map(|(v, a)| round_to((v - a).abs(), 3));
    let fps = video.and_then(|s| {
        parse_rate(s.avg_frame_rate.as_deref())
            .or_else(|| parse_rate(s.r_frame_rate.as_deref()))
            .map(|r| round_to(r, 3))
    });

    Ok(StreamInfo {
        has_video: video.is_some(),
        has_audio: audio.is_some(),
        video_codec: video.and_then(|s| s.codec_name.clone()),
        audio_codec: audio.and_then(|s| s.codec_name.clone()),
        width: video.and_then(|s| s.width),
        height: video.and_then(|s| s.height),
        fps,
        duration: round_to(format_duration, 3),
        video_duration: video_duration.map(|d| round_to(d, 3)),
        audio_duration: audio_duration.map(|d| round_to(d, 3)),
        av_drift_seconds,
    })
}

fn analyze_streams(
    file: &Path,
    streams: &StreamInfo,
    duration: f64,
    options: &VerifyOptions,
    stop: &Stop,
) -> Result<(Option<AudioLoudness>, VisualHealth)> {
    let mut words = arguments!["-hide_banner", "-i", file];
    if streams.has_video {
        let vf = format!(
            "scale=270:-1,freezedetect=n=0.0003:d={:.3},blackdetect=d={:.3}:pix_th=0.02",
            options.freeze_min_duration.max(0.1),
            options.black_min_duration.max(0.05),
        );
        words.extend(arguments!["-vf", vf]);
    } else {
        words.push("-vn".into());
    }
    if streams.has_audio {
        words.extend(arguments!["-af", "ebur128=peak=true"]);
    } else {
        words.push("-an".into());
    }
    words.extend(arguments!["-f", "null", "-"]);

    let printed = Run::new("ffmpeg", words).patience(Duration::from_secs(180)).wait(stop)?;
    let stderr = &printed.errors;

    let audio = if streams.has_audio {
        let (lufs, peak) = parse_ebur128(stderr);
        Some(classify_audio(lufs, peak, options))
    } else {
        None
    };

    let visual = if streams.has_video {
        let black_spans = parse_black_spans(stderr, duration);
        let freeze_spans = parse_freeze_spans(stderr, duration);
        let black_ratio = span_ratio(&black_spans, duration);
        let freeze_ratio = span_ratio(&freeze_spans, duration);
        VisualHealth { black_spans, freeze_spans, black_ratio, freeze_ratio }
    } else {
        VisualHealth::default()
    };

    Ok((audio, visual))
}

fn classify_audio(lufs: Option<f64>, peak: Option<f64>, options: &VerifyOptions) -> AudioLoudness {
    let is_silence = match (lufs, peak) {
        (_, None) => true,
        (_, Some(p)) if !p.is_finite() || p <= -65.0 => true,
        (Some(i), _) if !i.is_finite() || i <= -69.5 => true,
        (None, _) => true,
        _ => false,
    };
    if is_silence {
        return AudioLoudness {
            integrated_lufs: None,
            true_peak_dbtp: peak.filter(|p| p.is_finite()).map(|p| round_to(p, 2)),
            is_silence: true,
            clipping: false,
            loudness_status: LoudnessStatus::Silent,
        };
    }
    let lufs_val = round_to(lufs.unwrap_or(-70.0), 2);
    let peak_val = round_to(peak.unwrap_or(-70.0), 2);
    let clipping = peak_val > options.max_true_peak_dbtp;
    let loudness_status = if lufs_val < options.target_lufs - options.lufs_tolerance {
        LoudnessStatus::TooQuiet
    } else if lufs_val > options.target_lufs + options.lufs_tolerance {
        LoudnessStatus::TooLoud
    } else {
        LoudnessStatus::Ok
    };
    AudioLoudness {
        integrated_lufs: Some(lufs_val),
        true_peak_dbtp: Some(peak_val),
        is_silence: false,
        clipping,
        loudness_status,
    }
}

fn build_report(
    bytes: u64,
    mb: f64,
    streams: StreamInfo,
    audio: Option<AudioLoudness>,
    visual: VisualHealth,
    options: &VerifyOptions,
) -> VerifyReport {
    let mut checks = Vec::new();
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    let mut push = |name: &str, status: VerifyStatus, message: String| {
        match status {
            VerifyStatus::Warn => warnings.push(message.clone()),
            VerifyStatus::Fail => errors.push(message.clone()),
            VerifyStatus::Pass => {}
        }
        checks.push(VerifyCheck { name: name.to_owned(), status, message });
    };

    // 1. Video stream presence & validity
    if streams.has_video && streams.duration > 0.0 {
        let dims = match (streams.width, streams.height) {
            (Some(w), Some(h)) => format!("{w}x{h}"),
            _ => "unknown size".to_owned(),
        };
        let fps = streams.fps.map_or_else(String::new, |f| format!(" @ {f:.2} fps"));
        push(
            "video_stream",
            VerifyStatus::Pass,
            format!("Video stream present ({dims}{fps}, {:.2} s)", streams.duration),
        );
    } else {
        push("video_stream", VerifyStatus::Fail, "Video stream is missing or has zero duration".to_owned());
    }

    // 2. Audio stream presence
    if streams.has_audio {
        let codec = streams.audio_codec.as_deref().unwrap_or("unknown");
        push("audio_stream", VerifyStatus::Pass, format!("Audio stream present ({codec})"));
    } else {
        let status = if options.require_audio { VerifyStatus::Fail } else { VerifyStatus::Warn };
        push("audio_stream", status, "No audio stream found".to_owned());
    }

    // 3. A/V duration drift
    if let Some(drift) = streams.av_drift_seconds {
        if drift > options.max_av_drift_seconds {
            push(
                "av_sync",
                VerifyStatus::Warn,
                format!("A/V duration drift is {drift:.2} s (exceeds {:.2} s limit)", options.max_av_drift_seconds),
            );
        } else {
            push("av_sync", VerifyStatus::Pass, format!("A/V sync within tolerance (drift {drift:.2} s)"));
        }
    }

    // 4. Audio loudness & true peak clipping
    if let Some(ref loudness) = audio {
        if loudness.is_silence {
            push("audio_clipping", VerifyStatus::Pass, "Audio is silence-only (no clipping)".to_owned());
            push("audio_loudness", VerifyStatus::Pass, "Audio is silence-only (loudness target skipped)".to_owned());
        } else {
            let peak = loudness.true_peak_dbtp.unwrap_or(-70.0);
            if loudness.clipping {
                push(
                    "audio_clipping",
                    VerifyStatus::Warn,
                    format!(
                        "Audio true peak {peak:.1} dBTP exceeds {:.1} dBTP limit (clipping risk)",
                        options.max_true_peak_dbtp
                    ),
                );
            } else {
                push("audio_clipping", VerifyStatus::Pass, format!("Audio true peak {peak:.1} dBTP is clean"));
            }

            let lufs = loudness.integrated_lufs.unwrap_or(-70.0);
            match loudness.loudness_status {
                LoudnessStatus::Ok => push(
                    "audio_loudness",
                    VerifyStatus::Pass,
                    format!(
                        "Integrated loudness {lufs:.1} LUFS is within {:.1} +/- {:.1} LUFS",
                        options.target_lufs, options.lufs_tolerance
                    ),
                ),
                LoudnessStatus::TooQuiet => push(
                    "audio_loudness",
                    VerifyStatus::Warn,
                    format!(
                        "Audio is too quiet ({lufs:.1} LUFS vs target {:.1} +/- {:.1} LUFS)",
                        options.target_lufs, options.lufs_tolerance
                    ),
                ),
                LoudnessStatus::TooLoud => push(
                    "audio_loudness",
                    VerifyStatus::Warn,
                    format!(
                        "Audio is too loud ({lufs:.1} LUFS vs target {:.1} +/- {:.1} LUFS)",
                        options.target_lufs, options.lufs_tolerance
                    ),
                ),
                LoudnessStatus::Silent => {}
            }
        }
    }

    // 5. Visual health: black frames
    if visual.black_spans.is_empty() {
        push("black_frames", VerifyStatus::Pass, "No black frame spans detected".to_owned());
    } else if visual.black_ratio > options.max_black_ratio {
        push(
            "black_frames",
            VerifyStatus::Warn,
            format!(
                "Black frames cover {:.0}% of the video ({} span(s), first at {:.1} s)",
                visual.black_ratio * 100.0,
                visual.black_spans.len(),
                visual.black_spans[0].start
            ),
        );
    } else {
        push(
            "black_frames",
            VerifyStatus::Warn,
            format!(
                "black at {:.1} s ({:.1} s total, {:.0}% of video)",
                visual.black_spans[0].start,
                visual.black_spans.iter().map(|s| s.duration).sum::<f64>(),
                visual.black_ratio * 100.0
            ),
        );
    }

    // 6. Visual health: frozen frames
    if visual.freeze_spans.is_empty() {
        push("frozen_frames", VerifyStatus::Pass, "No frozen frame spans detected".to_owned());
    } else if visual.freeze_ratio > options.max_freeze_ratio {
        push(
            "frozen_frames",
            VerifyStatus::Warn,
            format!(
                "Frozen frames cover {:.0}% of the video ({} span(s), first at {:.1} s)",
                visual.freeze_ratio * 100.0,
                visual.freeze_spans.len(),
                visual.freeze_spans[0].start
            ),
        );
    } else {
        push(
            "frozen_frames",
            VerifyStatus::Warn,
            format!(
                "frozen at {:.1} s ({:.1} s total, {:.0}% of video)",
                visual.freeze_spans[0].start,
                visual.freeze_spans.iter().map(|s| s.duration).sum::<f64>(),
                visual.freeze_ratio * 100.0
            ),
        );
    }

    let status = if checks.iter().any(|c| c.status == VerifyStatus::Fail) {
        VerifyStatus::Fail
    } else if checks.iter().any(|c| c.status == VerifyStatus::Warn) {
        VerifyStatus::Warn
    } else {
        VerifyStatus::Pass
    };

    VerifyReport {
        ok: status != VerifyStatus::Fail,
        status,
        bytes,
        mb,
        streams,
        audio,
        visual,
        checks,
        warnings,
        errors,
    }
}

/// Parses integrated loudness (LUFS) and true peak (dBTP/dBFS) from `ebur128=peak=true` stderr.
pub(crate) fn parse_ebur128(stderr: &str) -> (Option<f64>, Option<f64>) {
    static INTEGRATED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"I:\s*(-?\d+(?:\.\d+)?)\s*LUFS").unwrap());
    static PEAK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Peak:\s*(-inf|-?\d+(?:\.\d+)?)\s*dBFS").unwrap());
    static TPK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"TPK:\s*(-inf|-?\d+(?:\.\d+)?)\s*dBFS").unwrap());

    let section = stderr.rsplit_once("Summary:").map_or(stderr, |(_, tail)| tail);
    let lufs = INTEGRATED.captures_iter(section).last().and_then(|c| c[1].parse::<f64>().ok());
    let peak_raw =
        PEAK.captures_iter(section).last().or_else(|| TPK.captures_iter(stderr).last()).map(|c| c[1].to_owned());
    let peak = peak_raw.and_then(|raw| if raw == "-inf" { None } else { raw.parse::<f64>().ok() });
    (lufs, peak)
}

/// Parses `blackdetect` intervals from ffmpeg stderr.
pub(crate) fn parse_black_spans(stderr: &str, duration: f64) -> Vec<TimeSpan> {
    static BLACK: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"black_start:\s*([\d.]+)(?:\s+black_end:\s*([\d.]+))?(?:\s+black_duration:\s*([\d.]+))?").unwrap()
    });
    let mut spans = Vec::new();
    for cap in BLACK.captures_iter(stderr) {
        let Ok(start) = cap[1].parse::<f64>() else { continue };
        let end = cap.get(2).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or(duration.max(start));
        let dur = cap.get(3).and_then(|m| m.as_str().parse::<f64>().ok()).unwrap_or_else(|| (end - start).max(0.0));
        spans.push(TimeSpan { start: round_to(start, 3), end: round_to(end, 3), duration: round_to(dur, 3) });
    }
    spans
}

/// Parses `freezedetect` intervals from ffmpeg stderr, closing any unclosed trailing freeze at `duration`.
pub(crate) fn parse_freeze_spans(stderr: &str, duration: f64) -> Vec<TimeSpan> {
    static EVENT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"freeze_(start|end|duration):\s*([\d.]+)").unwrap());
    let mut spans = Vec::new();
    let mut open_start: Option<f64> = None;
    for cap in EVENT.captures_iter(stderr) {
        let Ok(val) = cap[2].parse::<f64>() else { continue };
        match &cap[1] {
            "start" => {
                if let Some(prev) = open_start.replace(val) {
                    let end = val.max(prev);
                    spans.push(TimeSpan {
                        start: round_to(prev, 3),
                        end: round_to(end, 3),
                        duration: round_to((end - prev).max(0.0), 3),
                    });
                }
            }
            "end" => {
                if let Some(start) = open_start.take() {
                    let end = val.max(start);
                    spans.push(TimeSpan {
                        start: round_to(start, 3),
                        end: round_to(end, 3),
                        duration: round_to((end - start).max(0.0), 3),
                    });
                }
            }
            _ => {}
        }
    }
    if let Some(start) = open_start {
        let end = duration.max(start);
        spans.push(TimeSpan {
            start: round_to(start, 3),
            end: round_to(end, 3),
            duration: round_to((end - start).max(0.0), 3),
        });
    }
    spans
}

fn span_ratio(spans: &[TimeSpan], duration: f64) -> f64 {
    if duration <= 0.0 || spans.is_empty() {
        return 0.0;
    }
    let total: f64 = spans.iter().map(|s| s.duration.max(0.0)).sum();
    round_to((total / duration).clamp(0.0, 1.0), 4)
}

fn parse_opt_f64(raw: Option<&str>) -> Option<f64> {
    raw.and_then(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0.0)
}

fn parse_rate(raw: Option<&str>) -> Option<f64> {
    let raw = raw?;
    let (num, den) = raw.split_once('/')?;
    let (num, den) = (num.parse::<f64>().ok()?, den.parse::<f64>().ok()?);
    (num > 0.0 && den > 0.0).then_some(num / den)
}

fn round_to(value: f64, places: i32) -> f64 {
    let scale = 10_f64.powi(places);
    (value * scale).round() / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ebur128_summary_and_silence() {
        let summary = "\
[Parsed_ebur128_0 @ 0x1] Summary:

  Integrated loudness:
    I:         -14.2 LUFS
    Threshold: -24.2 LUFS

  True peak:
    Peak:      -1.5 dBFS
";
        assert_eq!(parse_ebur128(summary), (Some(-14.2), Some(-1.5)));

        let silence = "\
[Parsed_ebur128_0 @ 0x1] Summary:
  Integrated loudness:
    I:         -70.0 LUFS
  True peak:
    Peak:       -inf dBFS
";
        let (lufs, peak) = parse_ebur128(silence);
        assert_eq!((lufs, peak), (Some(-70.0), None));
        let audio = classify_audio(lufs, peak, &VerifyOptions::default());
        assert!(audio.is_silence && !audio.clipping && audio.loudness_status == LoudnessStatus::Silent);
    }

    #[test]
    fn parses_black_and_unclosed_freeze_spans() {
        let log = "\
[Parsed_freezedetect_1 @ 0x1] lavfi.freezedetect.freeze_start: 1.5
[Parsed_blackdetect_2 @ 0x2] black_start:0.0 black_end:1.2 black_duration:1.2
";
        let black = parse_black_spans(log, 4.0);
        assert_eq!(black.len(), 1);
        assert!((black[0].duration - 1.2).abs() < 1e-6);

        let freeze = parse_freeze_spans(log, 4.0);
        assert_eq!(freeze.len(), 1);
        assert!((freeze[0].start - 1.5).abs() < 1e-6 && (freeze[0].end - 4.0).abs() < 1e-6);
    }

    #[test]
    fn verifies_synthetic_good_clipped_black_silent_and_missing_audio_clips() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let opts = VerifyOptions::default();

        // 1. Good clip: colorful testsrc2 (no black, no freeze) + -14 LUFS sine wave (peak ~ -11 dBTP).
        // FFmpeg `sine` defaults to -18 dBFS (~ -21.1 LUFS), so +7 dB lands right around -14 LUFS.
        let good = dir.path().join("good.mp4");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=3",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000:r=48000:d=3,volume=7dB",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            &good
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let report = verify_video(&good, &opts, &stop).unwrap();
        assert!(report.ok, "{report:?}");
        assert_eq!(report.status, VerifyStatus::Pass, "{report:?}");
        assert!(report.streams.has_video && report.streams.has_audio);
        assert_eq!((report.streams.width, report.streams.height), (Some(320), Some(180)));
        let audio = report.audio.as_ref().unwrap();
        assert!(!audio.is_silence && !audio.clipping && audio.loudness_status == LoudnessStatus::Ok, "{audio:?}");

        // 2. Clipped & too-loud clip: +20 dB over default sine -> exceeds -1.0 dBTP and -14 +/- 3 LUFS.
        let loud = dir.path().join("loud.mp4");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000:r=48000:d=2,volume=20dB",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            &loud
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let report = verify_video(&loud, &opts, &stop).unwrap();
        assert_eq!(report.status, VerifyStatus::Warn, "{report:?}");
        let audio = report.audio.as_ref().unwrap();
        assert!(audio.clipping, "expected clipping: {audio:?}");
        assert_eq!(audio.loudness_status, LoudnessStatus::TooLoud, "{audio:?}");

        // 2b. Quiet clip: -10 dB over default sine -> ~ -31 LUFS (TooQuiet, no clipping).
        let quiet = dir.path().join("quiet.mp4");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000:r=48000:d=2,volume=-10dB",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            &quiet
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let report = verify_video(&quiet, &opts, &stop).unwrap();
        let audio = report.audio.as_ref().unwrap();
        assert!(!audio.clipping && audio.loudness_status == LoudnessStatus::TooQuiet, "{audio:?}");

        // 3. Black & frozen clip: pure black for 3 s with silence audio (silence cleanly skipped).
        let black = dir.path().join("black.mp4");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            "color=black:s=320x180:r=30:d=3",
            "-f",
            "lavfi",
            "-i",
            "anullsrc=r=48000:cl=stereo",
            "-t",
            "3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            &black
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let report = verify_video(&black, &opts, &stop).unwrap();
        assert!(report.audio.as_ref().unwrap().is_silence, "{report:?}");
        assert!(report.visual.black_ratio > 0.8, "{report:?}");
        assert!(report.visual.freeze_ratio > 0.8, "{report:?}");
        assert!(report.checks.iter().any(|c| c.name == "black_frames" && c.status == VerifyStatus::Warn));
        assert!(report.checks.iter().any(|c| c.name == "frozen_frames" && c.status == VerifyStatus::Warn));

        // 4. Missing-audio clip: warns by default, fails when require_audio = true.
        let no_audio = dir.path().join("no-audio.mp4");
        let words = arguments![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=2",
            "-an",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            &no_audio
        ];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let warn_report = verify_video(&no_audio, &opts, &stop).unwrap();
        assert!(!warn_report.streams.has_audio && warn_report.audio.is_none());
        assert_eq!(warn_report.status, VerifyStatus::Warn);
        assert!(warn_report.ok);

        let strict_opts = VerifyOptions { require_audio: true, ..opts };
        let fail_report = verify_video(&no_audio, &strict_opts, &stop).unwrap();
        assert!(!fail_report.ok && fail_report.status == VerifyStatus::Fail);
    }
}
