//! Pictures of a video that do not come from its page.
//!
//! - [`Photo`]: pictures the user drops on a video.
//! - [`use_footage`], [`contact_sheet`]: parts of the user's own files, ready for the page.
//! - [`Whole`]: one of those files from start to end, to be cut by hand.
//! - [`mark_copies`]: copies of earlier versions, marked so that a window draws them as they are.
//! - [`Film`]: stretches of such files as one film.
//! - [`Join`]: pieces of footage as one wide cut.
//! - [`reframe`]: a wide cut in another frame shape.
//! - [`study`], [`main_colors`]: how somebody else's video is made.
//! - [`Package`]: a finished video as a project for Premiere, DaVinci Resolve or CapCut.
//!
//! Everything here blocks and runs `ffmpeg`. A [`Stop`] calls it off.

mod cache;
mod clip;
mod colors;
mod digits;
mod dress;
mod error;
mod film;
mod join;
mod moves;
mod package;
mod photo;
mod redact;
mod reframe;
mod shown;
mod strip;
mod study;
mod verify;
mod whole;

use std::{ffi::OsString, io, path::Path};

pub use cache::{CacheLimits, DEFAULT_MAX_CACHE_AGE, DEFAULT_MAX_CACHE_BYTES, RenderStats};
pub use clip::{contact_sheet, draw_frames, file_sheet, remove_frames, use_footage};
pub use colors::main_colors;
pub use dress::{Backdrop, Dress};
pub use error::Error;
pub use film::{Change, Film, Layer, LayerPicture, Shot};
pub use join::Join;
pub use moves::Pose;
pub use package::{Package, PackageLanguage, PackageScene, Packaged};
pub use photo::{MAX_PHOTO_BYTES, Photo, add_photo};
pub use redact::{
    BleepKind, BleepSpan, BlurBox, BlurMode, bleep_audio, bleep_filter, detect_face_blurs, face_blur_filter,
    select_face_boxes,
};
pub use reframe::{Reframe, Segment, Size, reframe};
pub use shown::mark_copies;
pub use strip::{ComparisonMoment, ComparisonStrip, DEFAULT_STRIP_MOMENTS, comparison_strip};
pub use study::{Study, scene_sheet, study};
pub use takeworks_programs::Stop;
pub use verify::{
    AudioLoudness, LoudnessStatus, StreamInfo, TimeSpan, VerifyCheck, VerifyOptions, VerifyReport, VerifyStatus,
    VisualHealth, verify_video,
};
pub use whole::{Copied, Whole, copy_light, expected_bytes, free_clip_name, light_file};

type Result<T, E = Error> = std::result::Result<T, E>;

/// The quickest encoder for H.264: the graphics chip on a Mac.
fn quick_h264() -> Vec<OsString> {
    let words: &[&str] = if cfg!(target_os = "macos") {
        &["-c:v", "h264_videotoolbox", "-b:v", "9M"]
    } else {
        &["-c:v", "libx264", "-preset", "veryfast", "-crf", "20"]
    };
    words.iter().map(OsString::from).collect()
}

/// Removes a folder. One that is not there is fine.
fn remove_folder(folder: &Path) -> io::Result<()> {
    match std::fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
