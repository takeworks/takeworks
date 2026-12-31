//! Reads sound files with `ffmpeg`.

use std::{ffi::OsString, path::Path};

use takeworks_programs::{Run, Stop, arguments};

use crate::Result;

/// The samples of any sound file, all channels in turn.
pub(crate) fn decode(
    stop: &Stop,
    file: &Path,
    before: &[&str],
    (channels, rate): (u8, u32),
    filter: Option<&str>,
) -> Result<Vec<f32>> {
    let mut all: Vec<OsString> = before.iter().map(OsString::from).collect();
    all.extend(arguments!["-i", file, "-vn", "-ac", channels.to_string(), "-ar", rate.to_string()]);
    all.extend(filter.into_iter().flat_map(|filter| arguments!["-af", filter]));
    all.extend(arguments!["-f", "f32le", "-"]);
    Ok(samples(&Run::ffmpeg(all).wait(stop)?.output))
}

/// Raw bytes as samples.
pub(crate) fn samples(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks::<4>().0.iter().map(|sample| f32::from_le_bytes(*sample)).collect()
}
