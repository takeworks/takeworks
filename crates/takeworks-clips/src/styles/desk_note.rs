//! `#desk-note`: notes written by hand, stuck on the picture.

use tiny_skia::{PathBuilder, Transform};

use super::{BLACK, Framing, MIDDLE, Moment, ORANGE, Painter, Picture, WHITE, ease, pop};
use crate::{
    HEIGHT, Result, WIDTH,
    canvas::{Canvas, Look, Rgb},
    clip::{group_at, line},
    text::Face,
};

/// Width of a note.
const NOTE: f32 = 700.0;
/// What is left of it for words.
const ROOM: f32 = NOTE - 90.0;

impl Painter<'_> {
    pub(super) fn desk_note(&mut self, picture: Picture<'_>, now: Moment) -> Result<Canvas> {
        let at = now.at;
        let framing = Framing { face: 0.5, zoom: 1.0 + 0.05 * at / self.clip.duration, down: 0.38 };
        let (mut canvas, _) = self.speaker(picture, now, (WIDTH, HEIGHT), framing)?;
        let highlights = &self.clip.highlights;
        let mut notes: Vec<(f64, &str, &str)> =
            highlights.iter().map(|shown| (shown.start, shown.text.as_str(), shown.small.as_str())).collect();
        // the title gets the first note, when there is time to read it
        if highlights.first().is_none_or(|first| first.start >= 1.6) {
            notes.insert(0, (0.0, &self.clip.plan.title, ""));
        }
        let current = notes.iter().filter(|note| note.0 <= at).count().saturating_sub(1);
        for n in current.saturating_sub(1)..=current {
            let (start, text, small) = notes[n];
            // the one before stays until the new one covers it
            if n < current && at >= notes[current].0 + 0.3 {
                continue;
            }
            let written =
                if n == current { (((at - start - 0.12) / 0.7).clamp(0.0, 1.0) * 20.0).floor() } else { 20.0 };
            let note = self.note(text, small, written as f32 / 20.0);
            let degrees = [5.0_f32, -4.0, 3.0, -6.0][n % 4];
            let (sine, cosine) = degrees.abs().to_radians().sin_cos();
            let height = note.pixels.width() as f32 * sine + note.pixels.height() as f32 * cosine;
            let look = if start > 0.0 {
                Look { scale: 0.7 + 0.3 * pop(at, start, 0.4), alpha: ease(at, start, 0.12) }
            } else {
                Look::PLAIN
            };
            let place = (MIDDLE + [30.0, -30.0][n % 2], f64::from(1225.0 + height / 2.0).max(1500.0));
            let alpha = Look::alpha(look.alpha);
            canvas.turned(degrees, place, look, |canvas| canvas.picture(&note.pixels, (0.0, 0.0), alpha));
        }
        if let Some(group) = group_at(&self.clip.captions, at, 0.35) {
            let text = self.bold(&line(group), 68.0, 900.0, WHITE).edge(7.0);
            canvas.text(&text, (MIDDLE, 1165.0), Look::PLAIN);
        }
        Ok(canvas)
    }

    /// A sheet of paper with this share of its words written.
    fn note(&self, words: &str, small: &str, written: f32) -> Canvas {
        let width = |text: &str, size: f32| self.fonts.width(Face::Hand, text, size);
        let mut size = if words.chars().count() < 24 { 128.0 } else { 100.0 };
        while size > 24.0 && words.split_whitespace().any(|word| width(word, size) > ROOM) {
            size -= 4.0;
        }
        let mut lines: Vec<(String, f32, Rgb)> = Vec::new();
        for word in words.split_whitespace() {
            match lines.last_mut() {
                Some((line, ..)) if width(&format!("{line} {word}"), size) <= ROOM => *line += &format!(" {word}"),
                _ => lines.push((word.to_owned(), size, BLACK)),
            }
        }
        let underlined = lines.len().saturating_sub(1);
        if !small.is_empty() {
            let fitting = (62.0 * ROOM / width(small, 62.0).max(1.0)).floor().min(62.0);
            lines.push((small.to_owned(), fitting, 0xA3_341C));
        }
        let height = lines.iter().map(|(_, size, _)| size * 1.12).sum::<f32>().floor() + 96.0;
        let mut left = lines.iter().map(|(line, ..)| line.chars().count()).sum::<usize>() as f32 * written;

        let mut note = Canvas::new(NOTE as u32 + 60, height as u32 + 70);
        let sheet = (f64::from(NOTE), f64::from(height));
        note.rectangle((34.0, 48.0), sheet, 0x14_100A, 70.0 / 255.0);
        note.rectangle((24.0, 30.0), sheet, 0xFB_F6E9, 1.0);
        let mut rule = 92.0;
        while rule < height - 20.0 {
            note.rectangle((52.0, f64::from(rule) + 29.0), (f64::from(NOTE) - 56.0, 3.0), 0xE2_D8C3, 1.0);
            rule += 62.0;
        }
        let mut y = 52.0;
        for (n, (line, size, color)) in lines.iter().enumerate() {
            let length = line.chars().count() as f32;
            let share = (left / length).clamp(0.0, 1.0);
            left -= length;
            if share > 0.0 {
                let end = width(line, *size);
                let mut ink = Canvas::new((46.0 + (end + 6.0) * share) as u32, height as u32);
                ink.text_from(&self.text(Face::Hand, line, *size, *color), (42.0, f64::from(y)), 1.0);
                if n == underlined {
                    let mut path = PathBuilder::new();
                    path.move_to(46.0, y + size * 1.08);
                    for step in 1..13 {
                        let step = step as f32;
                        path.line_to(46.0 + end * step / 12.0, y + size * 1.08 + 5.0 * (step * 1.3).sin());
                    }
                    if let Some(path) = path.finish() {
                        ink.stroke(&path, 9.0, ORANGE, 1.0, Transform::identity());
                    }
                }
                let middle = (f64::from(ink.pixels.width()) / 2.0 + 24.0, f64::from(ink.pixels.height()) / 2.0 + 30.0);
                note.picture(&ink.pixels, middle, Look::PLAIN);
            }
            y += (size * 1.12).floor();
        }
        // a strip of tape
        note.rectangle((285.0, 4.0), (190.0, 52.0), 0xF4_C85A, 205.0 / 255.0);
        note
    }
}
