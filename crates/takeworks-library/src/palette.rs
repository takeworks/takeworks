//! The colours of a finished video that viewers see most.

use std::path::PathBuf;

use image::{ImageReader, imageops::FilterType};

use crate::templates::COLOR;

const MAX_COLORS: usize = 6;
/// Squared distances between colours. Further than `FAR`, a pixel belongs to no colour of the page.
/// Closer than `ALIKE`, two colours look the same.
const FAR: i32 = 900;
const ALIKE: i32 = 2500;

type Rgb = [i32; 3];

fn distance(a: Rgb, b: Rgb) -> i32 {
    a.iter().zip(b).map(|(x, y)| (x - y) * (x - y)).sum()
}

fn parse(color: &str) -> Option<Rgb> {
    let part = |from: usize| i32::from_str_radix(color.get(from..from + 2)?, 16).ok();
    Some([part(1)?, part(3)?, part(5)?])
}

/// Colours written in the page, the most seen in the pictures first, without ones that look alike.
/// A picture that cannot be read is left out.
pub(crate) fn seen_colors(page: &str, pictures: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = COLOR.find_iter(page).map(|m| m.as_str().to_uppercase()).collect();
    names.sort();
    names.dedup();
    let colors: Vec<(String, Rgb)> = names.into_iter().filter_map(|name| Some((name.clone(), parse(&name)?))).collect();
    let mut seen = vec![0_u32; colors.len()];
    for path in pictures {
        let Some(picture) = ImageReader::open(path).ok().and_then(|file| file.decode().ok()) else { continue };
        for pixel in picture.resize_exact(36, 64, FilterType::CatmullRom).to_rgb8().pixels() {
            let pixel = pixel.0.map(i32::from);
            let nearest = colors.iter().enumerate().map(|(i, (_, color))| (distance(pixel, *color), i)).min();
            if let Some((_, i)) = nearest.filter(|(far, _)| *far < FAR) {
                seen[i] += 1;
            }
        }
    }
    let mut order: Vec<usize> = (0..colors.len()).filter(|i| seen[*i] > 0).collect();
    order.sort_by_key(|i| std::cmp::Reverse(seen[*i]));
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        if kept.len() < MAX_COLORS && kept.iter().all(|k| distance(colors[i].1, colors[*k].1) > ALIKE) {
            kept.push(i);
        }
    }
    kept.into_iter().map(|i| colors[i].0.clone()).collect()
}
