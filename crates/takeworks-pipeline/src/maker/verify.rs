//! Post-export MP4 quality gate and before/after comparison strip for a video.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_media::{
    ComparisonStrip, DEFAULT_STRIP_MOMENTS, VerifyOptions, VerifyReport, comparison_strip, verify_video,
};
use takeworks_programs::Stop;

use super::{Maker, write_json};
use crate::{Error, Result, work::busy};

/// Transient copy of the previous export, kept only long enough to render a before/after strip.
const PREVIOUS_EXPORT: &str = "build/previous-export.mp4";
/// Saved before/after comparison strip JPEG after a re-export.
const COMPARE_STRIP: &str = "shots/export-compare.jpg";
/// Metadata for the saved comparison strip.
const COMPARE_META: &str = "build/export-compare.json";
/// Latest automated verification report written after export.
const VERIFY_REPORT: &str = "build/verify.json";

/// Optional overrides accepted by `studio_verify` / MCP `verify_video`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct VerifyRequest {
    target_lufs: Option<f64>,
    lufs_tolerance: Option<f64>,
    max_true_peak_dbtp: Option<f64>,
    max_av_drift_seconds: Option<f64>,
    max_black_ratio: Option<f64>,
    max_freeze_ratio: Option<f64>,
    black_min_duration: Option<f64>,
    freeze_min_duration: Option<f64>,
    require_audio: Option<bool>,
}

impl VerifyRequest {
    fn into_options(self) -> VerifyOptions {
        let mut opts = VerifyOptions::default();
        if let Some(v) = self.target_lufs.filter(|v| v.is_finite()) {
            opts.target_lufs = v;
        }
        if let Some(v) = self.lufs_tolerance.filter(|v| v.is_finite() && *v > 0.0) {
            opts.lufs_tolerance = v;
        }
        if let Some(v) = self.max_true_peak_dbtp.filter(|v| v.is_finite()) {
            opts.max_true_peak_dbtp = v;
        }
        if let Some(v) = self.max_av_drift_seconds.filter(|v| v.is_finite() && *v >= 0.0) {
            opts.max_av_drift_seconds = v;
        }
        if let Some(v) = self.max_black_ratio.filter(|v| v.is_finite()) {
            opts.max_black_ratio = v.clamp(0.0, 1.0);
        }
        if let Some(v) = self.max_freeze_ratio.filter(|v| v.is_finite()) {
            opts.max_freeze_ratio = v.clamp(0.0, 1.0);
        }
        if let Some(v) = self.black_min_duration.filter(|v| v.is_finite() && *v > 0.0) {
            opts.black_min_duration = v;
        }
        if let Some(v) = self.freeze_min_duration.filter(|v| v.is_finite() && *v > 0.0) {
            opts.freeze_min_duration = v;
        }
        if let Some(v) = self.require_audio {
            opts.require_audio = v;
        }
        opts
    }
}

/// Keeps a copy of an existing exported MP4 before it is overwritten,
/// so a before/after comparison strip can be generated once the new MP4 is ready.
pub(super) fn snapshot_previous_export(folder: &Path, target: &Path) -> Option<PathBuf> {
    if !target.is_file() {
        return None;
    }
    let prev = folder.join(PREVIOUS_EXPORT);
    if let Some(parent) = prev.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&prev);
    // a copy, not a hard link: an export that writes in place must not change what is kept as the old file
    fs::copy(target, &prev).ok().map(|_| prev)
}

/// Runs the post-export MP4 quality gate, writes `build/verify.json`, and builds a before/after
/// comparison strip when `previous` is present (cleaning up the temporary previous MP4 afterwards).
pub(super) fn finalize_export_verification(
    folder: &Path,
    target: &Path,
    previous: Option<&Path>,
    stop: &Stop,
) -> Result<VerifyReport> {
    let report = verify_video(target, &VerifyOptions::default(), stop)?;
    let _ = fs::create_dir_all(folder.join("build"));
    let _ = write_json(&folder.join(VERIFY_REPORT), &report);

    if let Some(prev) = previous.filter(|p| p.is_file()) {
        let strip_path = folder.join(COMPARE_STRIP);
        match comparison_strip(prev, target, DEFAULT_STRIP_MOMENTS, &strip_path, stop) {
            Ok(strip) => {
                let _ = write_json(&folder.join(COMPARE_META), &strip);
            }
            Err(e) => takeworks_video::diagnostic!("export comparison strip skipped: {e}"),
        }
        let _ = fs::remove_file(prev);
    }
    Ok(report)
}

impl Maker {
    /// Runs the MP4 quality gate on this video's exported file and returns structured JSON.
    pub async fn studio_verify(&self, input: &Value) -> Result<Value> {
        let file = self.file();
        if !file.is_file() {
            return Err(Error::Refused("Export the video first before verifying it"));
        }
        let options = VerifyRequest::deserialize(input).unwrap_or_default().into_options();
        let folder = self.production.folder();
        busy(move |stop| {
            let report = verify_video(&file, &options, stop)?;
            let _ = fs::create_dir_all(folder.join("build"));
            let _ = write_json(&folder.join(VERIFY_REPORT), &report);
            let mut out = serde_json::to_value(&report).map_err(std::io::Error::other)?;
            out["file"] = json!(file.to_string_lossy());
            let strip_path = folder.join(COMPARE_STRIP);
            if strip_path.is_file() {
                let meta: Option<ComparisonStrip> =
                    fs::read(folder.join(COMPARE_META)).ok().and_then(|raw| serde_json::from_slice(&raw).ok());
                out["compare_strip"] = match meta {
                    Some(strip) => json!(strip),
                    None => json!({"path": strip_path.to_string_lossy()}),
                };
            }
            Ok(out)
        })
        .await
    }

    /// Reads the saved before/after comparison strip JPEG if one exists from a re-export.
    pub async fn studio_verify_strip(&self) -> Result<Option<Vec<u8>>> {
        let path = self.production.folder().join(COMPARE_STRIP);
        busy(move |_| if path.is_file() { Ok(Some(fs::read(path)?)) } else { Ok(None) }).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use takeworks_programs::{Run, arguments};

    use super::*;
    use crate::{maker::ByHand, testing::desk};

    #[tokio::test]
    async fn studio_verify_reports_metrics_and_before_after_strip_on_reexport() {
        let home = tempfile::tempdir().unwrap();
        let desk = Arc::new(desk(home.path()));
        let maker = desk.create_by_hand(ByHand::default()).await.unwrap();
        let folder = maker.production.folder();
        let target = maker.file();
        let stop = Stop::default();

        // Missing export is cleanly refused.
        assert!(maker.studio_verify(&json!({})).await.is_err());

        // First synthetic export (blue).
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=320x180:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000:r=48000:d=2,volume=7dB",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            &target
        ])
        .wait(&stop)
        .unwrap();
        let first_report = finalize_export_verification(&folder, &target, None, &stop).unwrap();
        assert!(first_report.ok);
        assert!(maker.studio_verify_strip().await.unwrap().is_none());

        // Snapshot before re-export, overwrite with a visibly different video, finalize verification.
        let prev = snapshot_previous_export(&folder, &target);
        assert!(prev.is_some());
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "color=c=yellow:s=320x180:r=30:d=2",
            "-f",
            "lavfi",
            "-i",
            "sine=f=1000:r=48000:d=2,volume=7dB",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-c:a",
            "aac",
            &target
        ])
        .wait(&stop)
        .unwrap();
        finalize_export_verification(&folder, &target, prev.as_deref(), &stop).unwrap();
        assert!(!prev.unwrap().exists(), "temporary previous export must be cleaned up");

        let json_report = maker.studio_verify(&json!({})).await.unwrap();
        assert_eq!(json_report["ok"], true);
        assert!(json_report["compare_strip"]["path"].is_string());
        assert!(json_report["compare_strip"]["changed_moments"].as_u64().unwrap() >= 1);
        let strip_bytes = maker.studio_verify_strip().await.unwrap().unwrap();
        assert!(strip_bytes.starts_with(&[0xff, 0xd8]), "strip must be a valid JPEG");
    }
}
