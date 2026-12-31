//! Mask resizing, silhouette cleanup, temporal smoothing, and person coverage statistics.

use std::collections::VecDeque;

/// Pixel value at or above which a pixel counts as confident foreground for hole sealing.
const SOLID_FOREGROUND: u8 = 180;
/// Pixel value at or above which a pixel counts as foreground for speckle removal.
const FOREGROUND: u8 = 110;
/// Connected foreground islands smaller than this share of the frame are removed as noise.
const MIN_ISLAND_SHARE: f32 = 0.003;
/// A bottom-edge cavity trapped below this vertical fraction of the frame is sealed (shirt hem gap).
const BOTTOM_CAVITY_CEILING: f32 = 0.72;
/// Bottom strip used to locate the horizontal span of the person at the bottom edge.
const BOTTOM_BAND_TOP: f32 = 0.90;
/// Minimum share of the frame a person must cover in a frame to count as present.
const MIN_PERSON_COVERAGE: f32 = 0.015;
/// Minimum share of frames that must contain a person for the clip to use a cut-out.
const MIN_PERSON_FRAMES: f32 = 0.15;
/// Pixel delta above which temporal smoothing gives way to crisp motion tracking.
const MOTION_THRESHOLD: i32 = 55;

/// Per-frame foreground statistics measured after cleanup.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct FrameMetrics {
    pub coverage: f32,
    pub head_y: f32,
    pub center_x: f32,
    pub bbox: [f32; 4],
}

/// Summary statistics across the whole clip.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ClipSummary {
    pub has_person: bool,
    pub coverage: f32,
    pub head_y: f32,
    pub center_x: f32,
    pub bbox: [f32; 4],
}

/// Motion-adaptive temporal smoother that calms edge jitter without blurring moving hands.
#[derive(Debug, Default)]
pub(crate) struct Smoother {
    previous: Vec<u8>,
}

impl Smoother {
    /// Blends `current` with the previous frame in place.
    pub(crate) fn apply(&mut self, current: &mut [u8]) {
        if self.previous.len() == current.len() {
            for (now, prev) in current.iter_mut().zip(&self.previous) {
                let diff = (i32::from(*now) - i32::from(*prev)).abs();
                let blended = if diff > MOTION_THRESHOLD {
                    (i32::from(*now) * 9 + i32::from(*prev) + 5) / 10
                } else {
                    (i32::from(*now) * 2 + i32::from(*prev) + 1) / 3
                };
                *now = blended as u8;
            }
        }
        self.previous.clear();
        self.previous.extend_from_slice(current);
    }
}

/// Bilinearly resizes a grayscale mask from `(src_w, src_h)` to `(dst_w, dst_h)`.
pub(crate) fn resize(src: &[u8], (src_w, src_h): (u32, u32), (dst_w, dst_h): (u32, u32)) -> Vec<u8> {
    let (sw, sh, dw, dh) = (src_w as usize, src_h as usize, dst_w as usize, dst_h as usize);
    if sw == dw && sh == dh && src.len() == sw * sh {
        return src.to_vec();
    }
    if sw == 0 || sh == 0 || src.len() < sw * sh {
        return vec![0; dw * dh];
    }
    let mut out = vec![0_u8; dw * dh];
    let scale_x = sw as f32 / dw as f32;
    let scale_y = sh as f32 / dh as f32;
    for y in 0..dh {
        let sy = ((y as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (sh - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(sh - 1);
        let fy = sy - y0 as f32;
        for x in 0..dw {
            let sx = ((x as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (sw - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(sw - 1);
            let fx = sx - x0 as f32;
            let top = f32::from(src[y0 * sw + x0]) * (1.0 - fx) + f32::from(src[y0 * sw + x1]) * fx;
            let bot = f32::from(src[y1 * sw + x0]) * (1.0 - fx) + f32::from(src[y1 * sw + x1]) * fx;
            out[y * dw + x] = (top * (1.0 - fy) + bot * fy).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// Cleans a grayscale mask: removes isolated speckles, fills interior holes and shallow bottom
/// shirt-hem gaps, and applies a gentle edge softening pass.
pub(crate) fn clean(mask: &mut [u8], (width, height): (u32, u32)) {
    let (w, h) = (width as usize, height as usize);
    let total = w * h;
    if total == 0 || mask.len() != total {
        return;
    }

    let mut fg: Vec<bool> = mask.iter().map(|&v| v >= FOREGROUND).collect();
    remove_speckles(mask, &mut fg, w, h);
    let solid: Vec<bool> = mask.iter().map(|&v| v >= SOLID_FOREGROUND).collect();
    fill_holes_and_bottom_gaps(mask, &solid, w, h);
    feather_edges(mask, w, h);
}

/// Zeroes out tiny disconnected foreground blobs caused by background noise.
fn remove_speckles(mask: &mut [u8], fg: &mut [bool], w: usize, h: usize) {
    let min_area = ((w * h) as f32 * MIN_ISLAND_SHARE).ceil() as usize;
    let mut visited = vec![false; w * h];
    let mut queue = VecDeque::new();
    let mut component = Vec::new();
    for start in 0..(w * h) {
        if !fg[start] || visited[start] {
            continue;
        }
        visited[start] = true;
        queue.push_back(start);
        component.clear();
        while let Some(idx) = queue.pop_front() {
            component.push(idx);
            for next in neighbors(idx, w, h) {
                if fg[next] && !visited[next] {
                    visited[next] = true;
                    queue.push_back(next);
                }
            }
        }
        if component.len() < min_area {
            for &idx in &component {
                fg[idx] = false;
                mask[idx] = 0;
            }
        }
    }
}

/// Fills enclosed holes inside the person and seals shallow cavities trapped along the bottom edge
/// under a shirt or crossed arms.
fn fill_holes_and_bottom_gaps(mask: &mut [u8], fg: &[bool], w: usize, h: usize) {
    let mut exterior = vec![false; w * h];
    let mut queue = VecDeque::new();

    // Find the horizontal span of the person near the bottom of the frame.
    let band_top = ((h as f32) * BOTTOM_BAND_TOP) as usize;
    let (mut bottom_left, mut bottom_right) = (w, 0_usize);
    for y in band_top..h {
        for x in 0..w {
            if fg[y * w + x] {
                bottom_left = bottom_left.min(x);
                bottom_right = bottom_right.max(x);
            }
        }
    }

    let mut seed = |idx: usize| {
        if !fg[idx] && !exterior[idx] {
            exterior[idx] = true;
            queue.push_back(idx);
        }
    };
    // Top, left, and right borders are always exterior background.
    for x in 0..w {
        seed(x);
    }
    for y in 0..h {
        seed(y * w);
        seed(y * w + w - 1);
    }
    // Bottom border pixels outside the person's bottom span are also exterior background.
    for x in 0..w {
        if bottom_left > bottom_right || x < bottom_left || x > bottom_right {
            seed((h - 1) * w + x);
        }
    }

    while let Some(idx) = queue.pop_front() {
        for next in neighbors(idx, w, h) {
            if !fg[next] && !exterior[next] {
                exterior[next] = true;
                queue.push_back(next);
            }
        }
    }

    // Any remaining bottom-border background component that reaches high into the frame (for
    // instance, open background between standing legs) is real exterior background; a shallow gap
    // trapped beneath the torso/shirt stays sealed.
    let ceiling = ((h as f32) * BOTTOM_CAVITY_CEILING) as usize;
    let mut checked = vec![false; w * h];
    let mut component = Vec::new();
    for x in 0..w {
        let start = (h - 1) * w + x;
        if fg[start] || exterior[start] || checked[start] {
            continue;
        }
        checked[start] = true;
        queue.push_back(start);
        component.clear();
        let mut min_y = h - 1;
        while let Some(idx) = queue.pop_front() {
            min_y = min_y.min(idx / w);
            component.push(idx);
            for next in neighbors(idx, w, h) {
                if !fg[next] && !exterior[next] && !checked[next] {
                    checked[next] = true;
                    queue.push_back(next);
                }
            }
        }
        if min_y < ceiling {
            for &idx in &component {
                exterior[idx] = true;
            }
        }
    }

    for i in 0..(w * h) {
        if !exterior[i] {
            mask[i] = 255;
        }
    }
}

/// Applies a 1-pass separable `[1, 2, 1] / 4` blur so cut-out edges anti-alias cleanly.
fn feather_edges(mask: &mut [u8], w: usize, h: usize) {
    if w < 3 || h < 3 {
        return;
    }
    let mut temp = vec![0_u8; w * h];
    for y in 0..h {
        let row = y * w;
        temp[row] = mask[row];
        temp[row + w - 1] = mask[row + w - 1];
        for x in 1..(w - 1) {
            let sum = u16::from(mask[row + x - 1]) + 2 * u16::from(mask[row + x]) + u16::from(mask[row + x + 1]);
            temp[row + x] = ((sum + 2) / 4) as u8;
        }
    }
    for x in 0..w {
        mask[x] = temp[x];
        mask[(h - 1) * w + x] = temp[(h - 1) * w + x];
    }
    for y in 1..(h - 1) {
        let row = y * w;
        for x in 0..w {
            let sum = u16::from(temp[row - w + x]) + 2 * u16::from(temp[row + x]) + u16::from(temp[row + w + x]);
            mask[row + x] = ((sum + 2) / 4) as u8;
        }
    }
}

fn neighbors(idx: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (idx % w, idx / w);
    let left = (x > 0).then(|| idx - 1);
    let right = (x + 1 < w).then(|| idx + 1);
    let up = (y > 0).then(|| idx - w);
    let down = (y + 1 < h).then(|| idx + w);
    [left, right, up, down].into_iter().flatten()
}

/// Measures coverage, head position, horizontal center, and bounding box of one cleaned mask.
pub(crate) fn measure(mask: &[u8], (width, height): (u32, u32)) -> FrameMetrics {
    let (w, h) = (width as usize, height as usize);
    let total = (w * h).max(1);
    let (mut count, mut sum_x) = (0_usize, 0_u64);
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0_usize, 0_usize);
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            if mask[row + x] >= 128 {
                count += 1;
                sum_x += x as u64;
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if count == 0 {
        return FrameMetrics::default();
    }
    let coverage = count as f32 / total as f32;
    let wf = w as f32;
    let hf = h as f32;
    FrameMetrics {
        coverage,
        head_y: min_y as f32 / hf,
        center_x: (sum_x as f32 / count as f32) / wf,
        bbox: [min_x as f32 / wf, min_y as f32 / hf, (max_x - min_x + 1) as f32 / wf, (max_y - min_y + 1) as f32 / hf],
    }
}

/// Summarizes per-frame statistics into a clip-level decision and median person placement.
pub(crate) fn summarize(frames: &[FrameMetrics]) -> ClipSummary {
    if frames.is_empty() {
        return ClipSummary::default();
    }
    let present: Vec<&FrameMetrics> = frames.iter().filter(|m| m.coverage >= MIN_PERSON_COVERAGE).collect();
    let share = present.len() as f32 / frames.len() as f32;
    if present.is_empty() || share < MIN_PERSON_FRAMES {
        return ClipSummary::default();
    }
    let median = |mut values: Vec<f32>| {
        values.sort_by(f32::total_cmp);
        values[values.len() / 2]
    };
    ClipSummary {
        has_person: true,
        coverage: median(present.iter().map(|m| m.coverage).collect()),
        head_y: median(present.iter().map(|m| m.head_y).collect()),
        center_x: median(present.iter().map(|m| m.center_x).collect()),
        bbox: [
            median(present.iter().map(|m| m.bbox[0]).collect()),
            median(present.iter().map(|m| m.bbox[1]).collect()),
            median(present.iter().map(|m| m.bbox[2]).collect()),
            median(present.iter().map(|m| m.bbox[3]).collect()),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_interior_hole_and_bottom_shirt_gap_without_filling_open_background() {
        let (w, h) = (100, 100);
        let mut mask = vec![0_u8; w * h];
        // A person torso occupying x=25..75, y=30..100
        for y in 30..100 {
            for x in 25..75 {
                mask[y * w + x] = 255;
            }
        }
        // An interior hole in the shirt
        for y in 50..60 {
            for x in 45..55 {
                mask[y * w + x] = 0;
            }
        }
        // A shallow gap under the shirt at the bottom center (y=86..100)
        for y in 86..100 {
            for x in 42..58 {
                mask[y * w + x] = 0;
            }
        }
        // A tiny isolated speckle in the top-left corner
        mask[5 * w + 5] = 255;
        mask[5 * w + 6] = 255;

        clean(&mut mask, (w as u32, h as u32));

        assert!(mask[55 * w + 50] >= 200, "interior hole should be filled");
        assert!(mask[95 * w + 50] >= 200, "shallow bottom gap under shirt should be sealed");
        assert!(mask[5 * w + 5] < 32, "tiny background speckle should be removed");
        assert!(mask[10 * w + 50] < 32, "open sky above head should stay background");
        assert!(mask[90 * w + 10] < 32, "background beside body should stay background");
    }

    #[test]
    fn keeps_tall_gap_between_legs_open() {
        let (w, h) = (100, 100);
        let mut mask = vec![0_u8; w * h];
        // Standing figure: torso y=20..60, two legs y=60..100 with a gap reaching up to y=60 (< 72)
        for y in 20..60 {
            for x in 30..70 {
                mask[y * w + x] = 255;
            }
        }
        for y in 60..100 {
            for x in 30..44 {
                mask[y * w + x] = 255;
            }
            for x in 56..70 {
                mask[y * w + x] = 255;
            }
        }
        clean(&mut mask, (w as u32, h as u32));
        assert!(mask[90 * w + 50] < 32, "tall gap between standing legs should remain open");
    }

    #[test]
    fn detects_absence_of_person() {
        let empty = vec![FrameMetrics::default(); 30];
        assert!(!summarize(&empty).has_person);
        let single_glitch = [FrameMetrics { coverage: 0.2, head_y: 0.2, center_x: 0.5, bbox: [0.2, 0.2, 0.5, 0.8] }]
            .into_iter()
            .chain(std::iter::repeat_n(FrameMetrics::default(), 29))
            .collect::<Vec<_>>();
        assert!(!summarize(&single_glitch).has_person, "one noisy frame out of 30 is not a person");
    }
}
