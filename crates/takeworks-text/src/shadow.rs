//! A soft shadow under a drawn text.

use takeworks_timeline::Color;
use tiny_skia::{Pixmap, PremultipliedColorU8};

/// How far the shadow lies below, and how soft it is, for letters of size 1. The interface types with the same ones.
const BELOW: f32 = 0.05;
const SOFT: f32 = 0.06;
/// How much of it is seen where it is full.
const STRENGTH: f32 = 0.7;

fn radius(size: f32) -> usize {
    // three boxes of this half width are about as soft as a bell curve
    ((SOFT * size).round() as usize).max(1)
}

/// How far it reaches beyond what it belongs to, in pixels.
pub(crate) fn reach(size: f32) -> f32 {
    (BELOW * size).round() + 3.0 * radius(size) as f32
}

/// The same picture with the shadow of everything in it. There has to be room for [`reach`].
pub(crate) fn under(drawn: &Pixmap, color: Color, size: f32) -> Option<Pixmap> {
    let (width, height) = (drawn.width() as usize, drawn.height() as usize);
    let mut soft: Vec<f32> = drawn.pixels().iter().map(|pixel| f32::from(pixel.alpha())).collect();
    let mut line = vec![0.0; width.max(height)];
    for _ in 0..3 {
        for y in 0..height {
            smear(&mut soft, y * width, 1, &mut line[..width], radius(size));
        }
        for x in 0..width {
            smear(&mut soft, x, width, &mut line[..height], radius(size));
        }
    }
    let below = (BELOW * size).round() as usize * width;
    let mut all = Pixmap::new(drawn.width(), drawn.height())?;
    for (i, (pixel, over)) in all.pixels_mut().iter_mut().zip(drawn.pixels()).enumerate() {
        let shade = i.checked_sub(below).map_or(0.0, |i| soft[i]) * STRENGTH;
        let seen = shade * (1.0 - f32::from(over.alpha()) / 255.0);
        let alpha = (f32::from(over.alpha()) + seen).round().min(255.0) as u8;
        let mix = |over: u8, own: u8| ((f32::from(over) + f32::from(own) * seen / 255.0).round() as u8).min(alpha);
        let Color([red, green, blue]) = color;
        let (red, green, blue) = (mix(over.red(), red), mix(over.green(), green), mix(over.blue(), blue));
        *pixel = PremultipliedColorU8::from_rgba(red, green, blue, alpha)?;
    }
    Some(all)
}

/// Every value becomes the average of those around it, along one row or column.
fn smear(all: &mut [f32], start: usize, step: usize, line: &mut [f32], radius: usize) {
    for (i, value) in line.iter_mut().enumerate() {
        *value = all[start + i * step];
    }
    let mut sum: f32 = line.iter().take(radius).sum();
    let wide = (2 * radius + 1) as f32;
    for i in 0..line.len() {
        sum += line.get(i + radius).copied().unwrap_or(0.0);
        all[start + i * step] = (sum / wide).max(0.0);
        sum -= i.checked_sub(radius).map_or(0.0, |i| line[i]);
    }
}
