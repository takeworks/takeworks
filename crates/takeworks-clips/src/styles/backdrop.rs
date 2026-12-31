//! `#backdrop`: very large words behind the speaker.

use fast_image_resize::{PixelType, images::ImageRef};

use super::{Framing, MIDDLE, Moment, Painter, Picture, WHITE, YELLOW, capitals, ease};
use crate::{
    Error, HEIGHT, Mask, Result, WIDTH,
    canvas::{Canvas, Look},
    clip::{group_at, line},
};

impl Painter<'_> {
    pub(super) fn backdrop(&mut self, picture: Picture<'_>, now: Moment, mask: Option<&Mask>) -> Result<Canvas> {
        let at = now.at;
        let framing = Framing { face: 0.5, zoom: 1.0 + 0.04 * at / self.clip.duration, down: 0.46 };
        let (mut canvas, crop) = self.speaker(picture, now, (WIDTH, HEIGHT), framing)?;
        let groups = self.clip.groups(26);
        let group = group_at(&groups, at, 0.5);
        let words = match (self.clip.highlight(at), group) {
            (Some(shown), _) => Some((capitals(&shown.text), shown.start, YELLOW)),
            (None, Some(group)) => {
                // the first of the longest words
                let longest = group.iter().rev().max_by_key(|word| word.text.chars().count());
                longest.map(|word| (capitals(&word.text), group[0].start, WHITE))
            }
            (None, None) => None,
        };
        if let Some((words, start, color)) = words {
            let speaker = canvas.pixels.data().to_vec();
            for pixel in canvas.pixels.data_mut().as_chunks_mut::<4>().0 {
                pixel[..3].iter_mut().for_each(|channel| *channel = (f32::from(*channel) * 0.62) as u8);
            }
            // the head covers only the feet of the letters, so the word can still be read
            let text = self.poster(&words, (1020.0, 250.0), color);
            let [_, top, _, bottom] = text.ink();
            let y = 290.0 - f64::from(bottom - top) * 0.15 + (1.0 - ease(at, start, 0.3)) * 90.0;
            canvas.ink(&text, (MIDDLE, y), Look::alpha(ease(at, start, 0.18)));
            if let Some(mask) = mask {
                let shares = self.enlarge(mask, crop)?;
                let below = canvas.pixels.data_mut().as_chunks_mut::<4>().0.iter_mut();
                for ((below, above), share) in below.zip(speaker.as_chunks::<4>().0).zip(shares.as_chunks::<4>().0) {
                    let share = u32::from(share[0]);
                    for (below, above) in below[..3].iter_mut().zip(above) {
                        let sum = u32::from(*above) * share + u32::from(*below) * (255 - share);
                        *below = ((sum + 127) / 255) as u8;
                    }
                }
            }
        }
        if let Some(group) = group {
            let text = self.bold(&line(group), 62.0, 900.0, WHITE).edge(6.0);
            canvas.text(&text, (MIDDLE, 1420.0), Look::PLAIN);
        }
        Ok(canvas)
    }

    /// The part of the mask that belongs to a part of the picture, in the size of the video.
    fn enlarge(&mut self, mask: &Mask, (left, top, wide, high): super::Crop) -> Result<Vec<u8>> {
        let scene = &self.clip.scene;
        let (across, down) = (f64::from(mask.width) / scene.width, f64::from(mask.height) / scene.height);
        let crop = (left * across, top * down, wide * across, high * down);
        let grey: Vec<u8> = mask.shares.iter().flat_map(|&share| [share; 4]).collect();
        let from = ImageRef::new(mask.width, mask.height, &grey, PixelType::U8x4).map_err(|_| Error::NoPicture)?;
        let mut shares = vec![0; (WIDTH * HEIGHT * 4) as usize];
        self.resize(&from, crop, &mut shares, (WIDTH, HEIGHT))?;
        Ok(shares)
    }
}
