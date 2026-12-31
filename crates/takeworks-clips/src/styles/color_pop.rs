//! `#color-pop`: black and white with very large words. The colour comes back while something important is said.

use super::{Framing, MIDDLE, Moment, ORANGE, Painter, Picture, WHITE, capitals, ease, pop};
use crate::{
    HEIGHT, Result, WIDTH,
    canvas::{Canvas, Look},
    clip::{group_at, line},
};

impl Painter<'_> {
    pub(super) fn color_pop(&mut self, picture: Picture<'_>, now: Moment) -> Result<Canvas> {
        let at = now.at;
        let zoom = if self.clip.is_closer(at) { 1.06 } else { 1.0 };
        let (mut canvas, _) = self.speaker(picture, now, (WIDTH, HEIGHT), Framing { face: 0.5, zoom, down: 0.4 })?;
        let color = self
            .clip
            .highlight(at)
            .map_or(0.0, |shown| ease(at, shown.start, 0.25).min(1.0 - ease(at, shown.end - 0.2, 0.2)));
        drain(canvas.pixels.data_mut(), color);
        if let Some(group) = group_at(&self.clip.groups(9), at, 0.35) {
            let text = self.poster(&capitals(&line(group)), (980.0, 260.0), if color > 0.5 { WHITE } else { ORANGE });
            canvas.ink(&text, (MIDDLE, 1430.0), Look::scale(0.86 + 0.14 * pop(at, group[0].start, 0.22)));
        }
        Ok(canvas)
    }
}

fn grey(pixel: &[u8]) -> u8 {
    let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(u32::from);
    ((red * 19_595 + green * 38_470 + blue * 7_471 + 0x8000) >> 16) as u8
}

/// Takes the colour out of a picture and gives it more contrast. `color` is the share of strong colour that stays.
fn drain(pixels: &mut [u8], color: f64) {
    let mut counts = [0_usize; 256];
    pixels.as_chunks::<4>().0.iter().for_each(|pixel| counts[usize::from(grey(pixel))] += 1);
    let contrast = contrast(counts);
    let color = if color > 0.01 { color as f32 } else { 0.0 };
    for pixel in pixels.as_chunks_mut::<4>().0 {
        let grey = grey(pixel);
        let plain = f32::from(contrast[usize::from(grey)]);
        for channel in &mut pixel[..3] {
            let strong = (f32::from(grey) + 1.35 * (f32::from(*channel) - f32::from(grey))).clamp(0.0, 255.0);
            *channel = (plain + (strong - plain) * color) as u8;
        }
    }
}

/// The new value of every grey, so that all but one percent at each end reach from black to white.
fn contrast(mut counts: [usize; 256]) -> [u8; 256] {
    let share = counts.iter().sum::<usize>() / 100;
    let mut counts_down = |numbers: &mut dyn Iterator<Item = usize>| {
        let mut left = share;
        for number in numbers {
            let less = left.min(counts[number]);
            counts[number] -= less;
            left -= less;
        }
    };
    counts_down(&mut (0..256));
    counts_down(&mut (0..256).rev());
    let darkest = counts.iter().position(|&count| count > 0).unwrap_or(0);
    let lightest = counts.iter().rposition(|&count| count > 0).unwrap_or(0);
    std::array::from_fn(|grey| {
        if lightest <= darkest {
            return grey as u8;
        }
        let scale = 255.0 / (lightest - darkest) as f64;
        ((grey as f64 - darkest as f64) * scale) as u8
    })
}
