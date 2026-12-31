//! Reads any audio or video file as mono samples, through the `ffmpeg` program.

use std::{path::Path, process::Command};

use crate::{Clip, Error};

/// Sample rate the analysis works at.
pub const SAMPLE_RATE: u32 = 22_050;

/// Longest stretch read when the clip has no end, in seconds.
const MAX_SECONDS: f64 = 600.0;

pub(crate) fn decode(path: &Path, clip: Clip) -> Result<Vec<f32>, Error> {
    let length = clip.end.map_or(MAX_SECONDS, |end| end - clip.start);
    if !(clip.start >= 0.0 && clip.start.is_finite() && length > 0.0 && length.is_finite()) {
        return Err(Error::InvalidClip);
    }
    let output = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-ss", &clip.start.to_string()])
        .args(["-t", &length.to_string(), "-i"])
        .arg(path)
        .args(["-vn", "-ac", "1", "-ar", &SAMPLE_RATE.to_string()])
        .args(["-f", "f32le", "-"])
        .output()
        .map_err(Error::FfmpegMissing)?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(Error::Decode(message.trim().to_owned()));
    }
    let (samples, _) = output.stdout.as_chunks::<4>();
    Ok(samples.iter().map(|b| f32::from_le_bytes(*b)).collect())
}
