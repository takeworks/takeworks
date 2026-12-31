//! How the copies a window plays say what their colours are.
//!
//! The player of macOS draws a film marked BT.709 lighter than its numbers, a middle grey by about 10 of 255. Photos,
//! texts and the page around it are drawn as they are, and so is everything in the export. A copy marked with the curve
//! of screens (sRGB) is drawn as it is too. Its numbers are the same, and finished videos keep the usual BT.709.

use std::{fs, path::Path};

use takeworks_programs::{Run, Stop, arguments};

use crate::Result;

/// The end of the filter that makes a copy.
pub(crate) const COPY_TAGS: &str = "setparams=color_primaries=bt709:color_trc=iec61966-2-1:colorspace=bt709";
/// The same for the encoder.
pub(crate) const COPY_COLOURS: [&str; 6] =
    ["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "iec61966-2-1"];

/// Marks the copies that an earlier version made for a video. No picture is encoded again. The answer: how many.
///
/// The new file takes the place of the old one in one step, so a copy is always whole.
pub fn mark_copies(video: &Path, stop: &Stop) -> Result<usize> {
    let Ok(files) = fs::read_dir(video.join("web/clips")) else { return Ok(0) };
    let mut marked = 0;
    for file in files.filter_map(|file| Some(file.ok()?.path())) {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if !name.ends_with(".mp4") || name.ends_with(".part.mp4") || !is_old(&file, stop)? {
            continue;
        }
        let half = file.with_extension("mark.part.mp4");
        let mut words = arguments!["-i", &file, "-map", "0", "-c", "copy"];
        words.extend(arguments!["-bsf:v", "h264_metadata=transfer_characteristics=13"]);
        words.extend(COPY_COLOURS.map(Into::into));
        words.extend(arguments!["-movflags", "+faststart", &half]);
        let done = Run::ffmpeg(words).wait(stop).map(drop).map_err(crate::Error::from);
        if let Err(e) = done.and_then(|()| Ok(fs::rename(&half, &file)?)) {
            let _ = fs::remove_file(half);
            return Err(e);
        }
        marked += 1;
    }
    Ok(marked)
}

/// Whether it is one of the copies of an earlier version.
fn is_old(file: &Path, stop: &Stop) -> Result<bool> {
    let entries = "stream=codec_name,color_transfer";
    let words = arguments!["-v", "error", "-select_streams", "v:0", "-show_entries", entries, "-of", "csv=p=0", file];
    // a damaged one stays as it is
    let printed = match Run::new("ffprobe", words).wait(stop) {
        Err(takeworks_programs::Error::Stopped) => return Err(takeworks_programs::Error::Stopped.into()),
        done => done.map(|done| done.output).unwrap_or_default(),
    };
    Ok(String::from_utf8_lossy(&printed).trim() == "h264,bt709")
}
