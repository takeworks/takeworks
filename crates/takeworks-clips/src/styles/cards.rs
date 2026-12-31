//! `#cards`: number cards, a chat, levels or steps.

use tiny_skia::{PathBuilder, Transform};

use super::{BLACK, Framing, GREY, MIDDLE, Moment, ORANGE, PAPER, Painter, Picture, RED, WHITE, YELLOW};
use super::{ease, fade_in, page, pop, put_below};
use crate::{
    HEIGHT, Kind, Result, WIDTH,
    canvas::{Canvas, Look, Panel, Rgb},
    clip::{Spoken, bare},
    text::Face,
};

const LEVELS: [Rgb; 4] = [YELLOW, ORANGE, RED, 0xA3_123A];
const LINE: Rgb = 0xE3_E0DC;

impl Painter<'_> {
    pub(super) fn cards(&mut self, picture: Picture<'_>, now: Moment) -> Result<Canvas> {
        if self.clip.plan.kind == Kind::Numbers {
            let mut canvas = self.numbers(picture, now)?;
            self.caption(&mut canvas, now.at, 1370.0, 92.0);
            return Ok(canvas);
        }
        let framing = Framing { face: 0.31, zoom: 1.0 + 0.05 * now.at / self.clip.duration, down: 0.42 };
        let (speaker, _) = self.speaker(picture, now, (WIDTH, 930), framing)?;
        let mut canvas = page(if self.clip.plan.kind == Kind::Levels { BLACK } else { PAPER });
        put_below(&mut canvas, &speaker.pixels, 990);
        match self.clip.plan.kind {
            Kind::Chat => self.chat(&mut canvas, now.at),
            Kind::Levels => self.levels(&mut canvas, now.at),
            Kind::Steps | Kind::Numbers => self.steps(&mut canvas, now.at),
        }
        self.caption(&mut canvas, now.at, 1690.0, 84.0);
        Ok(canvas)
    }

    /// Up to three words, with the one that is being said in yellow.
    fn caption(&self, canvas: &mut Canvas, at: f64, y: f64, size: f32) {
        let captions = &self.clip.captions;
        let Some(group) = crate::clip::group_at(captions, at, 0.4) else { return };
        let size = group.iter().map(|word| self.fonts.fit(Face::Bold, &word.text, size, 940.0)).fold(size, f32::min);
        let space = f64::from(self.fonts.width(Face::Bold, " ", size)) + 14.0;
        let widths: Vec<f64> =
            group.iter().map(|word| f64::from(self.fonts.width(Face::Bold, &word.text, size))).collect();
        let mut x = MIDDLE - (widths.iter().sum::<f64>() + space * (group.len() - 1) as f64) / 2.0;
        let scale = 0.9 + 0.1 * ease(at, group[0].start, 0.14);
        let current = group.iter().rposition(|word| word.start <= at + 1e-6);
        for (n, (word, width)) in group.iter().zip(widths).enumerate() {
            let is_said = Some(n) == current && at < word.end + 0.12;
            let text = self.text(Face::Bold, &word.text, size, if is_said { YELLOW } else { WHITE }).edge(9.0);
            let look = Look::scale(if is_said { scale * 1.05 } else { scale });
            canvas.text(&text, (x + width / 2.0, y), look);
            x += width + space;
        }
    }

    /// A title in one line, or in two of about the same length.
    fn title(&self, canvas: &mut Canvas, y: f64, size: f32, color: Rgb, width: f32, alpha: f64) {
        let title = self.clip.plan.title.as_str();
        let words: Vec<&str> = title.split_whitespace().collect();
        let mut lines = vec![title.to_owned()];
        if title.chars().count() > 18 && words.len() > 1 {
            let halves = |n: usize| (words[..n].join(" "), words[n..].join(" "));
            let uneven = |n: &usize| {
                let (first, second) = halves(*n);
                first.chars().count().abs_diff(second.chars().count())
            };
            if let Some((first, second)) = (1..words.len()).min_by_key(uneven).map(halves) {
                lines = vec![first, second];
            }
        }
        let size = lines.iter().map(|line| self.fonts.fit(Face::Bold, line, size, width)).fold(size, f32::min);
        for (n, line) in lines.iter().enumerate() {
            let down = (n as f64 - (lines.len() - 1) as f64 / 2.0) * f64::from(size) * 1.22;
            canvas.text(&self.text(Face::Bold, line, size, color), (MIDDLE, y + down), Look::alpha(alpha));
        }
    }

    fn numbers(&mut self, picture: Picture<'_>, Moment { at, source }: Moment) -> Result<Canvas> {
        let zoom = if self.clip.is_closer(at) { 1.07 } else { 1.0 };
        let framing = Framing { face: 0.5, zoom, down: 0.4 };
        let (mut canvas, _) = self.speaker(picture, Moment { at, source }, (WIDTH, HEIGHT), framing)?;
        let highlights = &self.clip.highlights;
        let title_end = highlights.first().map_or(3.2, |first| first.start.min(3.2));
        if at < title_end {
            let alpha = 1.0 - ease(at, title_end - 0.3, 0.3);
            let panel = Panel { width: 900.0, height: 210.0, radius: 36.0, color: PAPER, border: None };
            canvas.panel(panel, (MIDDLE, 215.0), Look { scale: 0.85 + 0.15 * pop(at, -0.3, 0.45), alpha });
            self.title(&mut canvas, 212.0, 66.0, BLACK, 820.0, alpha);
        }
        for (n, card) in highlights.iter().enumerate() {
            let end = highlights.get(n + 1).map_or(self.clip.duration + 1.0, |next| next.start).min(card.start + 3.4);
            if !(card.start..end).contains(&at) {
                continue;
            }
            let alpha = 1.0 - ease(at, end - 0.25, 0.25);
            let color = [YELLOW, PAPER, ORANGE, PAPER][n % 4];
            let panel = Panel { width: 860.0, height: 270.0, radius: 40.0, color, border: None };
            canvas.panel(panel, (MIDDLE, 225.0), Look { scale: pop(at, card.start, 0.45), alpha });
            let size = self.fonts.fit(Face::Bold, &card.text, 140.0, 780.0);
            let text = self.text(Face::Bold, &counted(&card.text, ease(at, card.start, 1.1)), size, BLACK);
            let y = if card.small.is_empty() { 225.0 } else { 196.0 };
            canvas.text(&text, (MIDDLE, y), Look::alpha(alpha * ease(at, card.start + 0.12, 0.2)));
            if !card.small.is_empty() {
                let small = self.bold(&card.small, 44.0, 780.0, BLACK);
                canvas.text(&small, (MIDDLE, 306.0), Look::alpha(alpha * ease(at, card.start + 0.15, 0.3)));
            }
        }
        Ok(canvas)
    }

    fn chat(&self, canvas: &mut Canvas, at: f64) {
        let clip = self.clip;
        let (Some((from, to)), Some(answer)) = (clip.plan.question, clip.plan.items.first()) else { return };
        let mut question: Vec<Spoken> =
            clip.words.iter().filter(|word| (from..=to).contains(&word.number)).cloned().collect();
        let Some(last) = question.last_mut() else { return };
        last.text = bare(&last.text).to_owned();
        let (asked, answered) = (question[0].start, clip.said_at(answer.at));
        let end = question[question.len() - 1].end + 0.25;

        let window = Panel { width: 1000.0, height: 850.0, radius: 44.0, color: WHITE, border: Some(LINE) };
        canvas.panel(window, (MIDDLE, 515.0), Look::scale(0.94 + 0.06 * ease(at, -0.2, 0.5)));
        canvas.panel(dot(26.0, YELLOW), (110.0, 150.0), Look::PLAIN);
        canvas.text_from(&self.text(Face::Medium, "New chat", 36.0, GREY), (145.0, 126.0), 1.0);
        if at < asked {
            return self.title(canvas, 505.0, 88.0, BLACK, 860.0, 1.0 - ease(at, asked - 0.25, 0.25));
        }

        let mut lines: Vec<Vec<&Spoken>> = vec![Vec::new()];
        for word in &question {
            let is_full = lines.last().is_some_and(|line| {
                let longer: Vec<&str> = line.iter().chain([&word]).map(|word| word.text.as_str()).collect();
                !line.is_empty() && self.fonts.width(Face::Medium, &longer.join(" "), 46.0) > 690.0
            });
            if is_full {
                lines.push(Vec::new());
            }
            if let Some(line) = lines.last_mut() {
                line.push(word);
            }
        }
        lines.truncate(6);
        let height = lines.len() as f64 * 62.0 + 54.0;
        let scale = pop(at, asked, 0.45);
        let bubble = Panel { width: 780.0, height, radius: 38.0, color: BLACK, border: None };
        canvas.panel(bubble, (610.0, 205.0 + height / 2.0), Look::scale(scale));
        for (n, line) in lines.iter().enumerate() {
            let said: Vec<&str> = line.iter().filter(|word| word.start <= at).map(|word| word.text.as_str()).collect();
            if !said.is_empty() && scale > 0.9 {
                let text = self.text(Face::Medium, &said.join(" "), 46.0, WHITE);
                canvas.text_from(&text, (256.0, 230.0 + n as f64 * 62.0), 1.0);
            }
        }

        let y = 205.0 + height + 80.0;
        let shown = (answered - 0.5).min(end + 2.2).max(end);
        if end < at && at < shown {
            for n in 0..3 {
                let n = f64::from(n);
                let alpha = 0.35 + 0.65 * (at * 5.0 - n * 0.7).sin().abs();
                canvas.panel(dot(22.0, GREY), (110.0 + n * 36.0, y), Look::alpha(alpha));
            }
        }
        if at > shown {
            let alpha = ease(at, shown, 0.4);
            let is_known = at > answered;
            let color = if is_known { YELLOW } else { 0xF1_EFEC };
            let look = Look { scale: 1.0 + 0.03 * ease(at, answered, 0.3), alpha };
            let panel = Panel { width: 900.0, height: 110.0, radius: 28.0, color, border: None };
            canvas.panel(panel, (MIDDLE, y + 20.0 + (1.0 - alpha) * 30.0), look);
            if is_known {
                let text = self.bold(&answer.text, 54.0, 820.0, BLACK);
                canvas.text(&text, (MIDDLE, y + 20.0), Look::scale(pop(at, answered, 0.45)));
            } else {
                let waiting = Panel { width: 560.0, height: 24.0, radius: 12.0, color: 0xDA_D6D1, border: None };
                canvas.panel(waiting, (410.0, y + 20.0), Look::alpha(alpha));
            }
        }
    }

    fn levels(&self, canvas: &mut Canvas, at: f64) {
        let items = &self.clip.highlights;
        let count = items.len();
        let height = (645 / count.max(1)) as f64 - 24.0;
        let title = self.bold(&self.clip.plan.title, 56.0, 980.0, WHITE);
        canvas.text(&title, (MIDDLE, 120.0), fade_in(at, 0.0, 0.4));
        for (n, item) in items.iter().enumerate() {
            let y = 210.0 + n as f64 * (height + 24.0) + height / 2.0;
            let color = LEVELS[n % LEVELS.len()];
            let shape = (n, count, height);
            level(canvas, shape, y, color, 0.13 * ease(at, 0.1 + n as f64 * 0.12, 0.35));
            if at <= item.start {
                continue;
            }
            level(canvas, shape, y - (1.0 - ease(at, item.start, 0.45)) * 50.0, color, ease(at, item.start, 0.3));
            let room = 880.0 * (n as f64 + 0.5) / count as f64 - 60.0;
            if f64::from(self.fonts.width(Face::Bold, &item.text, 40.0)) > room {
                // it stands next to its level
                let text = self.bold(&item.text, 44.0, 330.0, color);
                let half = f64::from(self.fonts.width(Face::Bold, &item.text, text.size)) / 2.0;
                let x = (MIDDLE + room / 2.0 + 60.0 + half).min(f64::from(WIDTH) - 30.0 - half);
                canvas.text(&text, (x, y - height * 0.1), fade_in(at, item.start + 0.15, 0.35));
            } else {
                let text = self.bold(&item.text, 54.0, room as f32, if n > 1 { WHITE } else { BLACK });
                canvas.text(&text, (MIDDLE, y + 4.0), Look::scale(pop(at, item.start + 0.12, 0.45)));
            }
        }
    }

    fn steps(&self, canvas: &mut Canvas, at: f64) {
        let items = &self.clip.highlights;
        let count = items.len();
        let height = ((620 / count.max(1)) as f64 - 22.0).min(170.0);
        self.title(canvas, 165.0, 70.0, BLACK, 940.0, ease(at, 0.0, 0.3));
        let top = 300.0 + (640.0 - count as f64 * (height + 22.0)) / 2.0;
        for (n, item) in items.iter().enumerate() {
            let y = top + n as f64 * (height + 22.0) + height / 2.0;
            let there = ease(at, 0.15 + n as f64 * 0.1, 0.35);
            let is_said = at > item.start;
            let is_current = is_said && items.get(n + 1).is_none_or(|next| at < next.start);
            let row = Panel { width: 960.0, height, radius: 34.0, color: 0xE9_E6E2, border: None };
            canvas.panel(row, (MIDDLE, y), Look::alpha(there));
            if is_said {
                let row = if is_current {
                    Panel { color: YELLOW, ..row }
                } else {
                    Panel { color: WHITE, border: Some(LINE), ..row }
                };
                let scale = 0.96 + 0.04 * pop(at, item.start, 0.45);
                canvas.panel(row, (MIDDLE, y), Look { scale, alpha: ease(at, item.start, 0.2) });
                let text = self.bold(&item.text, 56.0, 740.0, BLACK);
                let up = f64::from(text.ascent()) * 0.62;
                canvas.text_from(&text, (210.0, y - up), ease(at, item.start + 0.05, 0.25));
            }
            let number = self.text(Face::Bold, &(n + 1).to_string(), 56.0, if is_said { BLACK } else { 0xB5_AFA9 });
            canvas.text(&number, (130.0, y), Look::alpha(there));
        }
    }
}

/// A circle.
fn dot(size: f64, color: Rgb) -> Panel {
    Panel { width: size, height: size, radius: size / 2.0, color, border: None }
}

/// One level of a pyramid: its number from the top, how many there are, and its height.
fn level(canvas: &mut Canvas, (number, count, height): (usize, usize, f64), y: f64, color: Rgb, alpha: f64) {
    if alpha <= 0.01 {
        return;
    }
    let (number, count) = (number as f64, count as f64);
    let upper = (880.0 * number / count + 10.0).max(8.0) as f32 / 2.0;
    let lower = (880.0 * (number + 1.0) / count - 10.0) as f32 / 2.0;
    let mut path = PathBuilder::new();
    path.move_to(-upper, 6.0);
    path.line_to(upper, 6.0);
    path.line_to(lower, height as f32);
    path.line_to(-lower, height as f32);
    path.close();
    let Some(path) = path.finish() else { return };
    // drawn on its own first, because its edge and its inside overlap
    let mut shape = Canvas::new(900, height as u32 + 8);
    let middle = Transform::from_translate(450.0, 0.0);
    shape.fill(&path, color, 1.0, middle);
    shape.stroke(&path, 12.0, color, 1.0, middle);
    canvas.picture(&shape.pixels, (MIDDLE, y), Look::alpha(alpha));
}

/// A text with one number of 20 or more, while it counts up: `share` of it is reached.
fn counted(text: &str, share: f64) -> String {
    let is_number = |c: char| c.is_ascii_digit() || c == ',' || c == '.';
    let Some(from) = text.find(|c: char| c.is_ascii_digit()) else { return text.to_owned() };
    let to = text[from..].find(|c| !is_number(c)).map_or(text.len(), |length| from + length);
    let (number, after) = (&text[from..to], &text[to..]);
    let Ok(goal) = number.replace(',', "").parse::<u64>() else { return text.to_owned() };
    if goal < 20 || after.contains(|c: char| c.is_ascii_digit()) {
        return text.to_owned();
    }
    let digits = ((goal as f64 * share + 0.5) as u64).to_string();
    let mut reached = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if number.contains(',') && n > 0 && (digits.len() - n).is_multiple_of(3) {
            reached.push(',');
        }
        reached.push(digit);
    }
    format!("{}{reached}{after}", &text[..from])
}

#[cfg(test)]
mod tests {
    use super::counted;

    #[test]
    fn only_one_large_number_counts_up() {
        assert_eq!(counted("$12,000 a year", 0.5), "$6,000 a year");
        assert_eq!(counted("1,234,567", 1.0), "1,234,567");
        assert_eq!(counted("120", 0.0), "0");
        for same in ["12", "1.5 times", "30 of 40", "none"] {
            assert_eq!(counted(same, 0.1), same);
        }
    }
}
