//! The colours that fill the pictures of a video.

use std::path::PathBuf;

use image::{ImageReader, imageops::FilterType};

/// Colours a picture is first reduced to.
const GROUPS: usize = 24;
/// Pictures are made this small first, in pixels.
const SIDE: u32 = 48;
/// The squared distance under which two colours look the same.
const ALIKE: f64 = 2600.0;

type Rgb = [u8; 3];

/// The `most` colours seen most in these pictures, as `#RRGGBB`, without ones that look alike. A picture
/// that cannot be read is left out.
pub fn main_colors(pictures: &[PathBuf], most: usize) -> Vec<String> {
    let mut pixels: Vec<Rgb> = Vec::new();
    for file in pictures {
        if let Some(picture) = ImageReader::open(file).ok().and_then(|file| file.decode().ok()) {
            pixels.extend(picture.resize_exact(SIDE, SIDE, FilterType::CatmullRom).to_rgb8().pixels().map(|p| p.0));
        }
    }
    let mut groups = split(pixels);
    groups.sort_by_key(|group| std::cmp::Reverse(group.len()));
    let mut kept: Vec<[f64; 3]> = Vec::new();
    for color in groups.iter().map(|group| average(group)) {
        let distance = |other: &[f64; 3]| color.iter().zip(other).map(|(a, b)| (a - b).powi(2)).sum::<f64>();
        if kept.len() < most && kept.iter().all(|other| distance(other) > ALIKE) {
            kept.push(color);
        }
    }
    let name = |[r, g, b]: [f64; 3]| format!("#{:02X}{:02X}{:02X}", r as u8, g as u8, b as u8);
    kept.into_iter().map(name).collect()
}

fn average(group: &[Rgb]) -> [f64; 3] {
    [0, 1, 2].map(|part| {
        let sum: u64 = group.iter().map(|color| u64::from(color[part])).sum();
        (sum as f64 / group.len().max(1) as f64).round()
    })
}

/// Which part of the colours differs most in a group, and by how much.
fn spread(group: &[Rgb]) -> (u8, usize) {
    let range = |part: usize| {
        let values = || group.iter().map(|color| color[part]);
        values().max().unwrap_or_default() - values().min().unwrap_or_default()
    };
    (0..3).map(|part| (range(part), part)).max().unwrap_or_default()
}

/// Median cut: the group with the most pixels that still differ is halved until there are enough groups.
fn split(pixels: Vec<Rgb>) -> Vec<Vec<Rgb>> {
    let mut groups = if pixels.is_empty() { Vec::new() } else { vec![pixels] };
    while groups.len() < GROUPS {
        let weight = |group: &Vec<Rgb>| group.len() * usize::from(spread(group).0);
        let Some(i) = (0..groups.len()).max_by_key(|i| weight(&groups[*i])).filter(|i| weight(&groups[*i]) > 0) else {
            break;
        };
        let mut group = groups.swap_remove(i);
        let part = spread(&group).1;
        group.sort_unstable_by_key(|color| color[part]);
        // between two values, so that equal colours stay together
        let middle = group[group.len() / 2][part];
        let first = group[0][part];
        let at =
            group.partition_point(|color| if middle == first { color[part] <= first } else { color[part] < middle });
        let rest = group.split_off(at);
        groups.extend([group, rest]);
    }
    groups
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage};

    use super::*;

    #[test]
    fn colors_come_with_the_most_seen_first() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.png");
        // half green, much nearly white in two shades, a little red
        let color = |x, _| match x {
            0..240 => Rgb([10, 90, 40]),
            240..320 => Rgb([250, 250, 250]),
            320..430 => Rgb([244, 246, 250]),
            _ => Rgb([200, 20, 20]),
        };
        RgbImage::from_fn(480, 480, color).save(&file).unwrap();
        let missing = folder.path().join("b.png");
        let colors = main_colors(&[file, missing.clone()], 6);
        assert_eq!(colors.len(), 3, "{colors:?}");
        assert_eq!(colors[0], "#0A5A28");
        assert!(colors[1].starts_with("#F") && colors[2] == "#C81414", "{colors:?}");
        assert!(main_colors(&[missing], 6).is_empty());
    }
}
