//! Makes the finished file.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use takeworks_media::{draw_frames, remove_frames};
use takeworks_programs::{Run, Stop, arguments};
use takeworks_video::{ExportedFile, StepName};

use super::{
    Maker,
    check::{remove_folder, still_moments},
    rounded,
};
use crate::{Error, Result, work::busy};

/// Pictures of a cut's footage, one for each frame, while the page is recorded.
const FRAMES: &str = "frames";
/// Where a file is made.
pub(super) const WORK: &str = "export.part";

impl Maker {
    /// Where the finished file is.
    pub(super) fn file(&self) -> PathBuf {
        self.production.folder().join(format!("{}.mp4", self.production.id()))
    }

    /// Records the page frame by frame and joins it with the sound.
    pub(super) async fn export(&self) -> Result<()> {
        if self.is_from_timeline() {
            return self.export_timeline().await;
        }
        if self.production.read(|video| video.new_edits) {
            self.retake_photos().await?;
        }
        self.attach_edits()?;
        self.mix_effects().await?;
        let file = self.file();
        self.record_page(file.clone()).await?;
        self.production.step("Checking the file");
        let (megabytes, warnings) = busy(move |stop| inspect(&file, stop)).await?;
        self.production.change(|video| {
            let file = ExportedFile { version: video.version, mb: megabytes, warnings, ..ExportedFile::default() };
            video.mp4 = Some(file);
        });
        Ok(())
    }

    /// Makes a file of the page as it was drawn, with its sound.
    pub(super) async fn record_page(&self, target: PathBuf) -> Result<()> {
        let (video, folder) = (self.video(), self.production.folder());
        let uses_footage = video.is_cut || video.is_beat;
        if uses_footage {
            self.production.step("Extracting frames from the original");
            let folder = folder.clone();
            busy(move |stop| split_footage(&folder, stop)).await?;
        }
        self.production.step("Rendering frame by frame");
        let desk = self.desk.clone();
        busy(move |stop| {
            let program = desk.camera.program(stop)?.ok_or(Error::NoCamera)?;
            let work = new_work(&folder)?;
            let patience = if uses_footage || !video.footage.is_empty() { 1500 } else { 900 };
            let words = arguments!["video", folder.join("web"), &work, video.duration.to_string()];
            let recorder = Run::new(program, words)
                .environment(desk.camera.settings(video.frame(), video.has_safe_zone()))
                .patience(Duration::from_secs(patience));
            let recorded = draw_frames(&video.footage, &folder, stop)
                .map_err(Error::from)
                .and_then(|()| recorder.wait(stop).map_err(not_exported));
            remove_frames(&video.footage, &folder)?;
            remove_folder(&folder.join("web").join(FRAMES))?;
            recorded?;
            let sound = folder.join("build/mix.wav");
            let words = arguments![
                "-f",
                "concat",
                "-i",
                work.join("l.txt"),
                "-i",
                sound,
                "-c:v",
                "copy",
                "-c:a",
                "aac",
                "-b:a",
                "192k",
                "-movflags",
                "+faststart",
                work.join("whole.mp4")
            ];
            Run::ffmpeg(words).patience(Duration::from_secs(120)).wait(stop).map_err(not_exported)?;
            fs::rename(work.join("whole.mp4"), target)?;
            remove_folder(&folder.join(WORK))
        })
        .await
    }

    /// Splits the footage of a cut into pictures, for the time a page is recorded.
    pub(super) async fn split_footage(&self) -> Result<()> {
        let folder = self.production.folder();
        busy(move |stop| split_footage(&folder, stop)).await
    }

    /// Removes those pictures.
    pub(super) fn remove_footage_frames(&self) -> Result<()> {
        remove_folder(&self.production.web().join(FRAMES))
    }

    /// Saves the finished file where the user wants it.
    pub(super) async fn save_copy(&self, target: String) -> Result<()> {
        let (file, to) = (self.file(), target.clone());
        busy(move |_| Ok(takeworks_video::save_copy(&file, Path::new(&to))?)).await?;
        self.production.change(|video| video.saved = Some(target));
        Ok(())
    }

    /// Whether there is a finished file that shows the video as it is.
    pub(super) fn is_exported(&self) -> bool {
        self.production.read(|video| video.steps.is_done(StepName::Export)) && self.file().is_file()
    }
}

/// An empty place to record in, for this start of the app only. A recorder that outlived the app finds its own gone.
pub(super) fn new_work(folder: &Path) -> Result<PathBuf> {
    remove_folder(&folder.join(WORK))?;
    fs::create_dir_all(folder.join(WORK))?;
    Ok(folder.join(WORK).join(std::process::id().to_string()))
}

/// One picture for each frame, so that the recorder shows exact frames and does not depend on how fast it plays.
fn split_footage(folder: &Path, stop: &Stop) -> Result<()> {
    let web = folder.join("web");
    let frames = web.join(FRAMES);
    remove_folder(&frames)?;
    fs::create_dir_all(&frames)?;
    let words = arguments!["-i", web.join("footage.mp4"), "-q:v", "3", frames.join("%05d.jpg")];
    Run::ffmpeg(words).patience(Duration::from_secs(600)).wait(stop).map_err(|e| match e {
        takeworks_programs::Error::Failed { reason, .. } => Error::NoFrames(reason),
        other => other.into(),
    })?;
    Ok(())
}

fn not_exported(e: takeworks_programs::Error) -> Error {
    match e {
        takeworks_programs::Error::Failed { reason, .. } => Error::NotRecorded(reason),
        other => other.into(),
    }
}

/// The size of a file in MB, and the moments that stand still or are black.
fn inspect(file: &Path, stop: &Stop) -> Result<(f64, Vec<String>)> {
    let filter = "scale=270:-1,freezedetect=n=0.0003:d=2,blackdetect=d=0.3:pix_th=0.02";
    let words = arguments!["-hide_banner", "-i", file, "-vf", filter, "-an", "-f", "null", "-"];
    let printed = Run::new("ffmpeg", words).patience(Duration::from_secs(120)).wait(stop)?;
    #[expect(clippy::cast_precision_loss, reason = "a file is not that large")]
    let megabytes = fs::metadata(file)?.len() as f64 / 1e6;
    Ok((rounded(megabytes, 1), still_moments(&printed.errors)))
}
