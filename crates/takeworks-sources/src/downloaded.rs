//! Turns the downloaded parts of an online video into files for the library.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;
use tempfile::TempPath;

use crate::{Result, cut, program};

static NOT_IN_NAMES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[/\\:@#\x00-\x1f]").unwrap());

fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    format!("{}m{:02}s", seconds / 60, seconds % 60)
}

/// A file name such as `How ice forms (2m05s to 2m40s).mp4`.
pub fn clip_name(title: &str, from: f64, to: f64) -> String {
    let title = NOT_IN_NAMES.replace_all(title, " ");
    let title = cut(&title.split_whitespace().collect::<Vec<_>>().join(" "), 70);
    let title = title.trim_matches([' ', '.']);
    let title = if title.is_empty() { "Video" } else { title };
    format!("{title} ({} to {}).mp4", clock(from), clock(to))
}

/// Joins a downloaded picture and sound without changing their quality. `from` and `to` are seconds
/// in the original video, `offset` is the second of it at which the files start. The file goes away
/// with the returned path.
pub async fn join_clip(folder: &Path, from: f64, to: f64, offset: f64) -> Result<TempPath> {
    // each file needs its own start: the picture begins at a key frame, seconds before the sound
    let cut = async |file: PathBuf| -> Result<[OsString; 6]> {
        let start = program::start_time(&file).await?.unwrap_or(0.0);
        let at = (from - offset - start).max(0.0);
        let (at, length) = (format!("{at:.3}"), format!("{:.3}", to - from));
        Ok(["-ss".into(), at.into(), "-t".into(), length.into(), "-i".into(), file.into()])
    };
    let mut arguments: Vec<OsString> = cut(folder.join(PICTURE)).await?.into();
    let sound = folder.join(SOUND);
    if sound.is_file() {
        arguments.extend(cut(sound).await?);
        arguments.extend(["-map", "0:v:0", "-map", "1:a:0"].map(OsString::from));
    }
    let both = tempfile::Builder::new().suffix(".mp4").tempfile_in(folder)?.into_temp_path();
    arguments.extend(["-c", "copy", "-movflags", "+faststart", "-f", "mp4"].map(OsString::from));
    arguments.push(both.as_os_str().to_owned());
    program::ffmpeg(arguments, Duration::from_secs(300)).await?;
    Ok(both)
}

/// Names of the downloaded picture and sound. The steps that cut the video read them.
pub(crate) const PICTURE: &str = "source.mp4";
pub(crate) const SOUND: &str = "source.m4a";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        fragments::{self, tests::VIDEO},
        program::tests::serve,
        youtube::MediaLink,
    };

    /// Every picture of a video, small and grey.
    async fn pictures(file: &Path) -> Vec<Vec<u8>> {
        let ask = ["-v", "error", "-i", &file.to_string_lossy(), "-f", "rawvideo", "-pix_fmt", "gray", "-"]
            .map(OsString::from);
        let shown = program::run("ffmpeg", ask, Duration::from_secs(60)).await.unwrap();
        shown.output.as_chunks::<{ 64 * 64 }>().0.iter().map(|picture| picture.to_vec()).collect()
    }

    /// Versions of ffmpeg disagree about where a file of fragments starts. So this looks at the
    /// pictures: whatever the version says, the clip has to show the seconds that were asked for.
    #[tokio::test]
    async fn a_part_shows_the_right_seconds_with_any_ffmpeg() {
        let folder = tempfile::tempdir().unwrap();
        let whole = folder.path().join("whole.mp4");
        std::fs::write(&whole, &*VIDEO).unwrap();
        let server = serve(|_| (200, "video/mp4", VIDEO.clone())).await;
        let link = MediaLink { url: server, size: Some(VIDEO.len() as u64), ..MediaLink::default() };
        fragments::download(&link, 5.2, 8.5, &folder.path().join(PICTURE)).await.unwrap();

        let clip = join_clip(folder.path(), 6.0, 8.0, 0.0).await.unwrap();
        let (all, clip) = (pictures(&whole).await, pictures(&clip).await);
        assert_eq!(all.len(), 120);
        let second = |picture: &Vec<u8>| {
            let distance = |other: &Vec<u8>| picture.iter().zip(other).map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
            (0..all.len()).min_by_key(|i| -> u64 { distance(&all[*i]) }).unwrap() as f64 / 10.0
        };
        assert_eq!(second(&clip[0]), 6.0);
        assert!((7.8..8.3).contains(&second(clip.last().unwrap())), "{}", second(clip.last().unwrap()));
    }

    #[tokio::test]
    async fn joins_the_asked_seconds() {
        let folder = tempfile::tempdir().unwrap();
        let make = async |input: &str, codec: [&str; 2], name: &str| {
            let file = folder.path().join(name).to_string_lossy().into_owned();
            let arguments = ["-f", "lavfi", "-i", input, codec[0], codec[1], file.as_str()];
            program::ffmpeg(arguments, Duration::from_secs(60)).await.unwrap();
        };
        make("testsrc=s=64x64:r=10:d=8", ["-g", "10"], PICTURE).await;
        make("sine=d=8", ["-c:a", "aac"], SOUND).await;
        let both = join_clip(folder.path(), 102.0, 105.0, 100.0).await.unwrap();
        let ask = ["-v", "error", "-show_entries", "format=duration:stream=codec_type", "-of", "csv=p=0"];
        let ask = ask.map(OsString::from).into_iter().chain([both.as_os_str().to_owned()]);
        let found = program::run("ffprobe", ask, Duration::from_secs(20)).await.unwrap();
        let found = String::from_utf8(found.output).unwrap();
        assert!(found.contains("video") && found.contains("audio"), "{found}");
        let seconds: f64 = found.lines().last().unwrap().trim_matches(',').parse().unwrap();
        assert!((3.0..3.6).contains(&seconds), "{found}");
    }
}
