//! `#marker`: whole sentences on white paper. A marker goes over every word as it is said.

use super::{BLACK, Framing, MIDDLE, Moment, Painter, Picture, WHITE, YELLOW, ease, pop};
use crate::{
    HEIGHT, Result, WIDTH,
    canvas::{Canvas, Look, Panel},
    clip::{Spoken, group_at, line},
    text::Face,
};

const SIZE: f32 = 64.0;

impl Painter<'_> {
    pub(super) fn marker(&mut self, picture: Picture<'_>, now: Moment) -> Result<Canvas> {
        let at = now.at;
        let zoom = if self.clip.is_closer(at) { 1.06 } else { 1.0 };
        let (mut canvas, _) = self.speaker(picture, now, (WIDTH, HEIGHT), Framing { face: 0.5, zoom, down: 0.4 })?;
        if let Some(group) = group_at(&self.clip.groups(40), at, 0.6) {
            self.sheet(&mut canvas, group, at);
        }
        if let Some(shown) = self.clip.highlight(at) {
            let alpha = 1.0 - ease(at, shown.end - 0.2, 0.2);
            let text = self.bold(&shown.text, 120.0, 760.0, BLACK);
            let small = self.text(Face::Bold, &shown.small, 42.0, BLACK);
            let size = f64::from(text.size);
            let widest = self.fonts.width(Face::Bold, &shown.text, text.size);
            let widest = widest.max(self.fonts.width(Face::Bold, &shown.small, 42.0));
            let has_small = !shown.small.is_empty();
            let width = f64::from(widest).floor() + 110.0;
            let height = (size * 1.35).floor() + if has_small { 64.0 } else { 0.0 } + 30.0;
            let look = Look { scale: pop(at, shown.start, 0.45), alpha };
            canvas.turned(3.0, (MIDDLE, 225.0), look, |canvas| {
                let panel = Panel { width, height, radius: 34.0, color: YELLOW, border: None };
                canvas.panel(panel, (0.0, 0.0), Look::alpha(alpha));
                let half = |text: &crate::canvas::Text| f64::from(text.height()) / 2.0;
                canvas.text(&text, (0.0, 8.0 + half(&text) - height / 2.0), Look::alpha(alpha));
                if has_small {
                    canvas.text(&small, (0.0, height / 2.0 - 80.0 + half(&small)), Look::alpha(alpha));
                }
            });
        }
        Ok(canvas)
    }

    /// The sentence that is being said.
    fn sheet(&self, canvas: &mut Canvas, group: &[Spoken], at: f64) {
        let width = |text: &str| f64::from(self.fonts.width(Face::Bold, text, SIZE));
        let mut lines: Vec<Vec<Spoken>> = Vec::new();
        for word in group {
            match lines.last_mut() {
                Some(words) if width(&format!("{} {}", line(words), word.text)) <= 800.0 => words.push(word.clone()),
                _ => lines.push(vec![word.clone()]),
            }
        }
        let height = lines.len() as f64 * 92.0 + 54.0;
        let widest = lines.iter().map(|words| width(&line(words))).fold(0.0, f64::max);
        let sheet = Panel { width: widest.floor() + 96.0, height, radius: 34.0, color: WHITE, border: None };
        canvas.panel(sheet, (MIDDLE, 1400.0), Look::scale(0.94 + 0.06 * pop(at, group[0].start, 0.25)));
        for (n, words) in lines.iter().enumerate() {
            let mut x = MIDDLE - width(&line(words)) / 2.0;
            let y = 1400.0 - height / 2.0 + 27.0 + n as f64 * 92.0 + 46.0;
            for word in words {
                let wide = width(&word.text);
                let is_said = at >= word.start;
                let next = group.iter().map(|other| other.start).find(|&start| start > word.start);
                let share = ((at - word.start) / (word.end - word.start).clamp(0.08, 0.22)).clamp(0.0, 1.0);
                let alpha = 1.0 - ease(at, (word.end + 0.3).min(next.unwrap_or(f64::INFINITY)), 0.12);
                let marked = ((wide + 20.0) * share).floor();
                if is_said && alpha > 0.02 && marked > 24.0 {
                    let mark = Panel { width: marked, height: 74.0, radius: 12.0, color: YELLOW, border: None };
                    canvas.panel(mark, (x - 10.0 + marked / 2.0, y), Look::alpha(alpha));
                }
                let text = self.text(Face::Bold, &word.text, SIZE, if is_said { BLACK } else { 0xB9_B3AD });
                canvas.text_from(&text, (x - 4.0, y - f64::from(text.ascent()) * 0.64), 1.0);
                x += wide + width(" ");
            }
        }
    }
}
