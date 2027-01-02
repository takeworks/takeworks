//! Compact before/after comparison strip for visual verification of re-renders and edits.

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use serde::{Deserialize, Serialize};
use takeworks_library::probe;
use takeworks_programs::{Run, Stop, arguments};

use crate::{Error, Result, digits};

/// Default number of timestamp columns on a before/after strip.
pub const DEFAULT_STRIP_MOMENTS: usize = 6;
/// Width and height of each video thumbnail in the comparison strip.
const THUMB: (u32, u32) = (320, 320);
/// Height of the top header strip ("BEFORE" / timestamp) and divider strip ("AFTER").
const HEADER_H: u32 = 34;
/// Horizontal gap between timestamp columns.
const GAP: u32 = 6;
/// Per-channel color delta counted as a visible pixel difference.
const VISIBLE_DELTA: u8 = 18;
/// Minimum percent of changed pixels for a moment to count as visually changed.
const CHANGED_THRESHOLD: f64 = 0.05;

/// Visual difference summary at one sampled timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonMoment {
    /// Timestamp sampled, in seconds.
    pub second: f64,
    /// Percentage of pixels visibly different between `before` and `after` (`0.0..=100.0`).
    pub diff_percent: f64,
}

/// Metadata returned by [`comparison_strip`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComparisonStrip {
    /// Output JPEG path.
    pub path: PathBuf,
    /// Strip image width in pixels.
    pub width: u32,
    /// Strip image height in pixels.
    pub height: u32,
    /// Per-timestamp difference metrics, in chronological order.
    pub moments: Vec<ComparisonMoment>,
    /// Number of sampled moments whose visual diff exceeded the change threshold.
    pub changed_moments: usize,
}

/// Generates a compact 2-row JPEG comparing `before` (top row) and `after` (bottom row) at `count`
/// evenly spaced timestamps, writing atomically to `target`.
pub fn comparison_strip(
    before: &Path,
    after: &Path,
    count: usize,
    target: &Path,
    stop: &Stop,
) -> Result<ComparisonStrip> {
    let before_info = probe(before);
    let after_info = probe(after);
    let duration = before_info.seconds.max(after_info.seconds);
    if duration <= 0.0 || before_info.size.is_none() || after_info.size.is_none() {
        return Err(Error::NoPicture);
    }

    let count = count.clamp(1, 12);
    let times: Vec<f64> = (0..count)
        .map(|i| {
            let t = duration * (i as f64 + 0.5) / count as f64;
            (t * 100.0).round() / 100.0
        })
        .collect();

    let work = tempfile::tempdir()?;
    let before_frame = |i: usize| work.path().join(format!("b-{i:02}.jpg"));
    let after_frame = |i: usize| work.path().join(format!("a-{i:02}.jpg"));
    let shape = format!(
        "scale={}:{}:force_original_aspect_ratio=decrease,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black",
        THUMB.0, THUMB.1, THUMB.0, THUMB.1
    );

    // Extract frames in small parallel batches.
    let extract = |src: &Path, max_dur: f64, out_fn: &(dyn Fn(usize) -> PathBuf + Sync)| -> Result<()> {
        for chunk in (0..count).collect::<Vec<_>>().chunks(4) {
            thread::scope(|scope| {
                for &i in chunk {
                    let ts = times[i].min((max_dur - 0.04).max(0.0));
                    let out = out_fn(i);
                    let shape = &shape;
                    scope.spawn(move || {
                        let mut words = arguments!["-ss", format!("{ts:.2}"), "-i", src, "-frames:v", "1"];
                        words.extend(arguments!["-vf", shape, "-q:v", "3", "-update", "1", out]);
                        let _ = Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop);
                    });
                }
            });
            stop.check()?;
        }
        Ok(())
    };

    extract(before, before_info.seconds, &before_frame)?;
    extract(after, after_info.seconds, &after_frame)?;

    let cols = count as u32;
    let width = cols * THUMB.0 + cols.saturating_sub(1) * GAP;
    let row_h = HEADER_H + THUMB.1;
    let height = row_h * 2 + GAP;
    let mut sheet = RgbImage::from_pixel(width, height, Rgb([18, 18, 20]));

    let mut moments = Vec::with_capacity(count);
    let mut changed_moments = 0;

    for (i, &second) in times.iter().enumerate() {
        let x = i as u32 * (THUMB.0 + GAP);
        let y_top_hdr = 0;
        let y_top_img = HEADER_H;
        let y_bot_hdr = row_h + GAP;
        let y_bot_img = y_bot_hdr + HEADER_H;

        let img_before = image::open(before_frame(i)).ok().map(|p| p.to_rgb8());
        let img_after = image::open(after_frame(i)).ok().map(|p| p.to_rgb8());

        if let Some(ref img) = img_before {
            imageops::replace(&mut sheet, img, i64::from(x), i64::from(y_top_img));
        }
        if let Some(ref img) = img_after {
            imageops::replace(&mut sheet, img, i64::from(x), i64::from(y_bot_img));
        }

        let diff_percent = match (&img_before, &img_after) {
            (Some(a), Some(b)) => pixel_diff_percent(a, b),
            (None, None) => 0.0,
            _ => 100.0,
        };
        if diff_percent >= CHANGED_THRESHOLD {
            changed_moments += 1;
        }
        moments.push(ComparisonMoment { second, diff_percent });

        let top_label = if i == 0 { format!("BEFORE {second:.1}s") } else { format!("{second:.1}s") };
        let bot_label = if i == 0 { format!("AFTER {diff_percent:.1}%") } else { format!("{diff_percent:.1}%") };
        digits::write(&mut sheet, &top_label, (x + 8, y_top_hdr + 9), 2);
        digits::write(&mut sheet, &bot_label, (x + 8, y_bot_hdr + 9), 2);
    }

    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut encoded = Vec::new();
    sheet.write_with_encoder(JpegEncoder::new_with_quality(&mut encoded, 85)).map_err(io::Error::other)?;
    let tmp = target.with_extension(format!("{}.part.jpg", std::process::id()));
    fs::write(&tmp, encoded)?;
    fs::rename(&tmp, target)?;

    Ok(ComparisonStrip { path: target.to_path_buf(), width, height, moments, changed_moments })
}

fn pixel_diff_percent(a: &RgbImage, b: &RgbImage) -> f64 {
    let total = (a.width() * a.height()).max(1);
    let changed = a
        .pixels()
        .zip(b.pixels())
        .filter(|(pa, pb)| pa.0.iter().zip(pb.0).any(|(x, y)| x.abs_diff(y) > VISIBLE_DELTA))
        .count();
    let pct = changed as f64 * 100.0 / f64::from(total);
    (pct * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_before_after_strip_with_accurate_diff_metrics() {
        let dir = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let before = dir.path().join("before.mp4");
        let after = dir.path().join("after.mp4");
        let strip_path = dir.path().join("compare.jpg");

        // `before`: solid blue for 3 seconds.
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=30:d=3",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            &before
        ])
        .wait(&stop)
        .unwrap();

        // `after`: blue for the first half, bright yellow for the second half.
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=30:d=3,drawbox=x=0:y=0:w=iw:h=ih:color=yellow:t=fill:enable='gte(t,1.5)'",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            &after
        ])
        .wait(&stop)
        .unwrap();

        let strip = comparison_strip(&before, &after, 4, &strip_path, &stop).unwrap();
        assert_eq!(strip.moments.len(), 4);
        assert!(strip_path.is_file());
        let img = image::open(&strip_path).unwrap();
        assert_eq!((img.width(), img.height()), (strip.width, strip.height));
        // First two timestamps (< 1.5s) are nearly identical; last two (>= 1.5s) differ sharply.
        assert!(strip.moments[0].diff_percent < 1.0, "{:?}", strip.moments);
        assert!(strip.moments[1].diff_percent < 1.0, "{:?}", strip.moments);
        assert!(strip.moments[2].diff_percent > 40.0, "{:?}", strip.moments);
        assert!(strip.moments[3].diff_percent > 40.0, "{:?}", strip.moments);
        assert_eq!(strip.changed_moments, 2);
    }
}
