//! Draws the words and the objects that lie on the picture of a video.
//!
//! The preview and the finished file show the very same picture of a text, so they cannot differ.

mod object;
mod shadow;
mod shape;

use std::{collections::HashMap, fs, path::Path as File};

use rustybuzz::{Face, ttf_parser::Tag};
use takeworks_timeline::{Align, Color, Font, Text};
use tiny_skia::{FillRule, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform};
use unicode_normalization::UnicodeNormalization;

pub use object::draw_shape;
pub use shape::outline;

/// From one line to the next, for letters of size 1. The interface writes with the same one.
pub const LINE: f32 = 1.24;
/// How far the box reaches beyond the lines, at the sides and above and below.
const BOX: (f32, f32) = (0.34, 0.16);
/// How round the box is.
const ROUND: f32 = 0.22;
/// How far the edge reaches around the letters.
const EDGE: f32 = 0.075;
/// Room around everything, in pixels, so that soft edges are whole.
const ROOM: f32 = 2.0;
/// The longest side of a picture.
const LONGEST: f32 = 8000.0;

/// Why a text could not be drawn.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A font could not be read.
    #[error("Could not read a font: {0}")]
    Io(#[from] std::io::Error),
    /// A font is broken.
    #[error("The font {0} is broken")]
    BadFont(&'static str),
    /// The picture could not be made.
    #[error("Could not draw the text")]
    NotDrawn,
}

/// The fonts that can be chosen.
#[derive(Debug)]
pub struct Fonts(HashMap<Font, Vec<u8>>);

/// The picture of a text. Its middle belongs at the place of the text.
#[derive(Debug)]
pub struct Drawn {
    /// The picture. Where nothing is drawn, it is clear.
    pub pixels: Pixmap,
    /// Characters none of the fonts has. They are left out.
    pub missing: String,
}

impl Drawn {
    /// The picture as a file.
    pub fn png(&self) -> Result<Vec<u8>, Error> {
        self.pixels.encode_png().map_err(|_| Error::NotDrawn)
    }
}

/// A line, measured in pixels.
#[derive(Debug, Default)]
struct Line {
    path: Option<Path>,
    /// The word with another colour, when it is here.
    light: Option<Path>,
    width: f32,
}

/// Draws letters of one size with one font, and with the others where it lacks a character.
struct Pen<'a> {
    /// The chosen font first.
    faces: Vec<Face<'a>>,
    size: f32,
    /// More room after each letter, in pixels.
    spacing: f32,
}

impl Fonts {
    /// Reads them in the folder of the page's scripts.
    pub fn read(folder: &File) -> Result<Self, Error> {
        let mut fonts = HashMap::new();
        for font in Font::ALL {
            let data = fs::read(folder.join(font.file()))?;
            Face::from_slice(&data, 0).ok_or(Error::BadFont(font.file()))?;
            fonts.insert(font, data);
        }
        Ok(Self(fonts))
    }

    fn face(&self, font: Font) -> Option<Face<'_>> {
        let mut face = Face::from_slice(self.0.get(&font)?, 0)?;
        if let Some(weight) = font.weight() {
            face.set_variations(&[rustybuzz::Variation { tag: Tag::from_bytes(b"wght"), value: weight.into() }]);
        }
        Some(face)
    }

    /// The characters none of the fonts has, each once.
    pub fn missing(&self, words: &str) -> String {
        let faces = Font::ALL.into_iter().filter_map(|font| self.face(font)).collect();
        Pen { faces, size: 1.0, spacing: 0.0 }.missing(&words.nfc().collect::<String>())
    }

    /// Draws a text for a frame of this size.
    pub fn draw(&self, text: &Text, frame: (u32, u32)) -> Result<Drawn, Error> {
        self.draw_with(text, None, false, frame)
    }

    /// Draws a caption: its lines are about as long as each other. `light`: a word in another colour, counted from 0.
    /// Every letter is in the same place whichever word it is.
    pub fn draw_caption(&self, text: &Text, light: Option<(usize, Color)>, frame: (u32, u32)) -> Result<Drawn, Error> {
        self.draw_with(text, light, true, frame)
    }

    fn draw_with(
        &self,
        text: &Text,
        light: Option<(usize, Color)>,
        is_even: bool,
        (width, height): (u32, u32),
    ) -> Result<Drawn, Error> {
        let size = text.size as f32 * width.min(height) as f32 / 1080.0;
        let others = Font::ALL.into_iter().filter(|font| *font != text.font);
        let faces = std::iter::once(text.font).chain(others).filter_map(|font| self.face(font)).collect();
        let pen = Pen { faces, size, spacing: text.spacing as f32 * size };
        let leading = LINE * text.leading as f32 * size;
        // marks that were typed on their own become one letter with what they belong to
        let words: String = text.words.nfc().collect();
        let missing = pen.missing(&words);
        let is_drawn = |c: &char| !missing.contains(*c);
        // a word that cannot be drawn at all is not counted
        let light = light.map(|(word, color)| {
            let before = words.split_whitespace().take(word).filter(|word| word.chars().any(|c| is_drawn(&c)));
            (before.count(), color)
        });
        let words: String = words.chars().filter(is_drawn).collect();
        let edge = if text.outline.is_some() { EDGE * size } else { 0.0 };
        let (side, above) = if text.background.is_some() { (BOX.0 * size, BOX.1 * size) } else { (edge, edge) };
        let widest = (text.width as f32 * width as f32 - 2.0 * side).max(size);
        let lines = if is_even { pen.wrap_even(&words, widest) } else { pen.wrap(&words, widest) };
        let lines: Vec<Line> = match light {
            None => lines.iter().map(|line| pen.line(line)).collect(),
            Some((word, _)) => pen.lit(&words, &lines, word),
        };
        // the room after the last letter would push a line out of the middle
        let trim = |line: Line| Line { width: (line.width - pen.spacing.min(line.width)).max(0.0), ..line };
        let lines: Vec<Line> = lines.into_iter().map(trim).collect();

        let block = lines.iter().map(|line| line.width).fold(0.0, f32::max);
        let tall = lines.len() as f32 * leading;
        let first = (leading - pen.ascent() - pen.descent()) / 2.0 + pen.ascent();
        // every line as a path around the middle of the text
        let place = |i: usize, line: &Line, path: &Option<Path>| {
            let x = match text.align {
                Align::Left => 0.0,
                Align::Center => (block - line.width) / 2.0,
                Align::Right => block - line.width,
            };
            let to = Transform::from_translate(x - block / 2.0, i as f32 * leading + first - tall / 2.0);
            path.clone()?.transform(to)
        };
        let paths = |choose: fn(&Line) -> &Option<Path>| -> Vec<Path> {
            lines.iter().enumerate().filter_map(|(i, line)| place(i, line, choose(line))).collect()
        };
        let (lit, paths) = (paths(|line| &line.light), paths(|line| &line.path));

        // letters may reach out of their line: a hook at the side, two marks on a capital
        let ink = paths.iter().chain(&lit).map(Path::bounds);
        let (mut x, mut y) = (block / 2.0 + side, tall / 2.0 + above);
        for ink in ink {
            x = x.max(ink.right() + edge).max(edge - ink.left());
            y = y.max(ink.bottom() + edge).max(edge - ink.top());
        }
        let reach = text.shadow.map_or(0.0, |_| shadow::reach(size));
        let (x, y) = ((x + reach + ROOM).min(LONGEST / 2.0), (y + reach + ROOM).min(LONGEST / 2.0));
        // even sides, so that the middle is between two pixels at every size
        let half = |side: f32| side.ceil() as u32;
        let mut pixels = Pixmap::new(half(x) * 2, half(y) * 2).ok_or(Error::NotDrawn)?;
        let middle = Transform::from_translate(half(x) as f32, half(y) as f32);
        if let Some(color) = text.background {
            let (x, y) = (block / 2.0 + side, tall / 2.0 + above);
            if let Some(shape) = rounded(x, y, (ROUND * size).min(y)) {
                pixels.fill_path(&shape, &paint(color), FillRule::Winding, middle, None);
            }
        }
        if let Some(color) = text.outline {
            let stroke = Stroke { width: 2.0 * edge, line_join: LineJoin::Round, ..Stroke::default() };
            for path in paths.iter().chain(&lit) {
                pixels.stroke_path(path, &paint(color), &stroke, middle, None);
            }
        }
        for path in &paths {
            pixels.fill_path(path, &paint(text.color), FillRule::Winding, middle, None);
        }
        for path in &lit {
            let color = light.map_or(text.color, |(_, color)| color);
            pixels.fill_path(path, &paint(color), FillRule::Winding, middle, None);
        }
        if let Some(color) = text.shadow {
            pixels = shadow::under(&pixels, color, size).ok_or(Error::NotDrawn)?;
        }
        Ok(Drawn { pixels, missing })
    }
}

impl Pen<'_> {
    fn scale(&self, face: &Face) -> f32 {
        self.size / face.units_per_em() as f32
    }

    /// Pixels above the baseline that the chosen font asks for.
    fn ascent(&self) -> f32 {
        self.faces.first().map_or(self.size, |face| f32::from(face.ascender()) * self.scale(face))
    }

    fn descent(&self) -> f32 {
        self.faces.first().map_or(0.0, |face| -f32::from(face.descender()) * self.scale(face))
    }

    fn find(&self, c: char) -> Option<usize> {
        self.faces.iter().position(|face| face.glyph_index(c).is_some())
    }

    /// What no font has, each once.
    fn missing(&self, words: &str) -> String {
        words.chars().filter(|c| *c != '\n' && self.find(*c).is_none()).fold(String::new(), |mut all, c| {
            if !all.contains(c) {
                all.push(c);
            }
            all
        })
    }

    fn line(&self, words: &str) -> Line {
        let (mut path, mut width) = (PathBuilder::new(), 0.0);
        let mut rest = words;
        while let Some(first) = rest.chars().next() {
            let found = self.find(first).unwrap_or(0);
            let end = rest.char_indices().find(|(_, c)| self.find(*c).unwrap_or(found) != found);
            let (piece, after) = rest.split_at(end.map_or(rest.len(), |(at, _)| at));
            let Some(face) = self.faces.get(found) else { break };
            let scale = self.scale(face);
            let (letters, advance) = shape::spaced(face, piece, self.spacing / scale);
            let to = Transform::from_scale(scale, scale).post_translate(width, 0.0);
            if let Some(letters) = letters.and_then(|letters| letters.transform(to)) {
                path.push_path(&letters);
            }
            width += advance * scale;
            rest = after;
        }
        Line { path: path.finish(), light: None, width }
    }

    /// These lines word by word, with one word apart from the others. `words`: the whole text.
    fn lit(&self, words: &str, lines: &[String], light: usize) -> Vec<Line> {
        let space = self.line(" ").width;
        let mut all = words.split_whitespace();
        let (mut word, mut rest) = (0, all.next().unwrap_or(""));
        let mut line = |line: &String| {
            let (mut path, mut lit, mut width) = (PathBuilder::new(), None, 0.0);
            for (i, piece) in line.split_whitespace().enumerate() {
                width += if i > 0 { space } else { 0.0 };
                let drawn = self.line(piece);
                let letters = drawn.path.and_then(|path| path.transform(Transform::from_translate(width, 0.0)));
                match letters {
                    Some(letters) if word == light => lit = Some(letters),
                    Some(letters) => path.push_path(&letters),
                    None => {}
                }
                width += drawn.width;
                // a word that is too wide goes on in the next line
                rest = rest.strip_prefix(piece).unwrap_or("");
                if rest.is_empty() {
                    (word, rest) = (word + 1, all.next().unwrap_or(""));
                }
            }
            Line { path: path.finish(), light: lit, width }
        };
        lines.iter().map(&mut line).collect()
    }

    /// As many lines as [`Self::wrap`] makes, but none of them much shorter than the others.
    fn wrap_even(&self, words: &str, widest: f32) -> Vec<String> {
        let even = |paragraph: &str| {
            let lines = self.wrap(paragraph, widest);
            let longest = paragraph.split_whitespace().map(|word| self.line(word).width).fold(0.0, f32::max);
            if lines.len() < 2 || longest > widest {
                return lines;
            }
            // the narrowest width that needs no further line
            let (mut low, mut high, mut best) = (longest, widest, lines);
            for _ in 0..10 {
                let middle = f32::midpoint(low, high);
                let narrower = self.wrap(paragraph, middle);
                if narrower.len() > best.len() {
                    low = middle;
                } else {
                    (high, best) = (middle, narrower);
                }
            }
            best
        };
        words.split('\n').flat_map(even).collect()
    }

    /// The lines, each at most this wide. A word that is wider alone is cut.
    fn wrap(&self, words: &str, widest: f32) -> Vec<String> {
        let fits = |line: &str| self.line(line).width <= widest;
        let mut lines = Vec::new();
        for paragraph in words.split('\n') {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let longer = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
                if fits(&longer) {
                    line = longer;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for c in word.chars() {
                    line.push(c);
                    if !fits(&line) && line.chars().count() > 1 {
                        line.pop();
                        lines.push(std::mem::replace(&mut line, c.into()));
                    }
                }
            }
            lines.push(line);
        }
        lines
    }
}

fn paint(Color([red, green, blue]): Color) -> Paint<'static> {
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color_rgba8(red, green, blue, 255);
    paint
}

/// A box around the origin with round corners. `x`, `y`: half its sides.
fn rounded(x: f32, y: f32, radius: f32) -> Option<Path> {
    if radius < 0.5 {
        return Some(PathBuilder::from_rect(Rect::from_ltrb(-x, -y, x, y)?));
    }
    // how far the handles of a curve are from the corner of a quarter of a circle
    let handle = radius * (1.0 - 0.552_284_8);
    let mut path = PathBuilder::new();
    path.move_to(-x + radius, -y);
    path.line_to(x - radius, -y);
    path.cubic_to(x - handle, -y, x, -y + handle, x, -y + radius);
    path.line_to(x, y - radius);
    path.cubic_to(x, y - handle, x - handle, y, x - radius, y);
    path.line_to(-x + radius, y);
    path.cubic_to(-x + handle, y, -x, y - handle, -x, y - radius);
    path.line_to(-x, -y + radius);
    path.cubic_to(-x, -y + handle, -x + handle, -y, -x + radius, -y);
    path.close();
    path.finish()
}

#[cfg(test)]
mod tests {
    use takeworks_timeline::Style;

    use super::*;

    const FRAME: (u32, u32) = (1080, 1920);

    fn fonts() -> Fonts {
        Fonts::read(&File::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/page")).unwrap()
    }

    /// Every Vietnamese letter, small and large.
    fn vietnamese() -> String {
        let marks = ["", "\u{300}", "\u{301}", "\u{303}", "\u{309}", "\u{323}"];
        let vowels = "aăâeêioôơuưy".chars();
        let small: String = vowels.flat_map(|vowel| marks.map(|mark| format!("{vowel}{mark}"))).collect();
        let small: String = small.nfc().chain("đ".chars()).collect();
        assert_eq!(small.chars().count(), 73);
        format!("{small}{}₫", small.to_uppercase())
    }

    #[test]
    fn every_font_has_every_vietnamese_letter() {
        let fonts = fonts();
        for font in Font::ALL {
            let face = fonts.face(font).unwrap();
            for letter in vietnamese().chars() {
                let glyph = face.glyph_index(letter);
                assert!(glyph.is_some_and(|glyph| glyph.0 > 0), "{} has no {letter}", font.name());
                let (path, _) = outline(&face, &letter.to_string());
                assert!(path.is_some(), "{} draws nothing for {letter}", font.name());
            }
        }
    }

    #[test]
    fn marks_look_the_same_however_they_were_typed() {
        let fonts = fonts();
        let draw = |words: &str| fonts.draw(&Style::Title.text(words), FRAME).unwrap().pixels;
        let apart: String = "Tiếng Việt Ở ĐÂU".nfd().collect();
        assert_ne!(apart, "Tiếng Việt Ở ĐÂU");
        assert_eq!(draw(&apart), draw("Tiếng Việt Ở ĐÂU"));
    }

    #[test]
    fn no_letter_touches_the_edge_of_its_picture() {
        let fonts = fonts();
        for font in Font::ALL {
            for style in Style::ALL {
                let text = Text { font, ..style.text("ẤỆỖ\ngjỵ") };
                let pixels = fonts.draw(&text, FRAME).unwrap().pixels;
                let (width, height) = (pixels.width(), pixels.height());
                let is_clear = |x, y| pixels.pixel(x, y).unwrap().alpha() == 0;
                let sides = (0..height).all(|y| is_clear(0, y) && is_clear(width - 1, y));
                assert!(sides && (0..width).all(|x| is_clear(x, 0) && is_clear(x, height - 1)), "{font:?} {style:?}");
            }
        }
    }

    #[test]
    fn only_the_colour_of_a_word_changes() {
        let fonts = fonts();
        let text = Style::Title.text("Nước đá nổi trên mặt nước 🧊 vì nó nhẹ hơn");
        let yellow = Color([0xf8, 0xc9, 0x3a]);
        let draw = |word| fonts.draw_caption(&text, Some((word, yellow)), FRAME).unwrap().pixels;
        let count = text.words.split_whitespace().count();
        let first = draw(0);
        let shape = |pixels: &Pixmap| pixels.pixels().iter().map(|pixel| pixel.alpha()).collect::<Vec<_>>();
        let lit = |pixels: &Pixmap| {
            pixels
                .pixels()
                .iter()
                .enumerate()
                .filter(|(_, p)| p.red() > 200 && p.blue() < 100)
                .map(|(i, _)| i)
                .collect()
        };
        let mut seen: Vec<Vec<usize>> = Vec::new();
        for word in 0..count {
            let pixels = draw(word);
            assert_eq!((pixels.width(), pixels.height()), (first.width(), first.height()));
            let off = shape(&pixels).iter().zip(shape(&first)).filter(|(a, b)| a.abs_diff(*b) > 2).count();
            assert_eq!(off, 0, "word {word} moves the others");
            seen.push(lit(&pixels));
        }
        // the ice cannot be drawn, so the word after it is lit in its place
        assert!(seen.iter().all(|word| word.len() > 100));
        assert!(seen[0].iter().all(|pixel| !seen[1].contains(pixel)));
        // a word that is wider than a line is lit in all its lines
        let wide = Text { width: 0.3, ..Style::Title.text("Nghiêngnghiêngnghiêngnghiêng rồi") };
        let pixels = fonts.draw_caption(&wide, Some((0, yellow)), FRAME).unwrap().pixels;
        let rows: Vec<usize> = lit(&pixels).iter().map(|pixel: &usize| pixel / pixels.width() as usize).collect();
        assert!(rows.last().unwrap() - rows[0] > 150, "{rows:?}");
    }

    #[test]
    fn words_stay_within_their_width() {
        let fonts = fonts();
        let long = "Đây là một câu dài hơn một dòng Nghiêngnghiêngnghiêngnghiêngnghiêngnghiêng";
        for style in Style::ALL {
            let text = Text { width: 0.5, ..style.text(long) };
            let drawn = fonts.draw(&text, FRAME).unwrap();
            assert!(drawn.pixels.width() <= 540 + 8, "{style:?} is {} wide", drawn.pixels.width());
            assert!(drawn.missing.is_empty());
        }
    }

    #[test]
    fn no_word_is_alone_on_the_last_line_of_a_caption() {
        let fonts = fonts();
        let pen = Pen { faces: vec![fonts.face(Font::BeVietnam).unwrap()], size: 60.0, spacing: 0.0 };
        for said in
            ["để mà xem, nó đặt một cái", "một phát, và bạn làm gì, bạn", "Ice floats because it takes up space"]
        {
            // the width at which only the last word does not fit
            let widest = pen.line(said).width - 1.0;
            let (old, lines) = (pen.wrap(said, widest), pen.wrap_even(said, widest));
            assert!(old.len() == 2 && !old[1].contains(' '), "{old:?}");
            assert!(lines.len() == 2 && lines.join(" ") == said, "{lines:?}");
            let width = |line: &String| pen.line(line).width;
            assert!((width(&lines[0]) - width(&lines[1])).abs() < widest * 0.3, "{lines:?}");
        }
        assert_eq!(pen.wrap_even("Ice floats", 900.0), ["Ice floats"]);
        assert_eq!(pen.wrap_even("one\ntwo", 900.0), ["one", "two"]);
    }

    #[test]
    fn room_between_letters_and_lines_is_what_was_asked_for() {
        let fonts = fonts();
        let size = |spacing, leading, words: &str| {
            let text = Text { spacing, leading, ..Style::Plain.text(words) };
            let pixels = fonts.draw(&text, FRAME).unwrap().pixels;
            (f64::from(pixels.width()), f64::from(pixels.height()))
        };
        // Plain has letters of 72 pixels. The room is also after the last letter, so that one word goes on as before
        let (near, far) = (size(0.0, 1.0, "Harbour"), size(0.2, 1.0, "Harbour"));
        assert!((far.0 - near.0 - 6.0 * 0.2 * 72.0).abs() <= 6.0, "{near:?} {far:?}");
        assert_eq!(near.1, far.1);
        let (near, far) = (size(0.0, 1.0, "one\ntwo\nten"), size(0.0, 1.5, "one\ntwo\nten"));
        assert!((far.1 - near.1 - 3.0 * 0.5 * 1.24 * 72.0).abs() <= 4.0, "{near:?} {far:?}");
        // a mark stays on its letter
        assert_eq!(size(0.2, 1.0, "Huế").0, size(0.2, 1.0, "Hu\u{ea}\u{301}").0);
    }

    #[test]
    fn a_shadow_is_soft_and_lies_under_the_letters() {
        let fonts = fonts();
        for style in Style::ALL {
            let plain = style.text("Harbour ở Huế");
            let shadow = Color([0, 0, 0]);
            let (without, with) = (
                fonts.draw(&plain, FRAME).unwrap().pixels,
                fonts.draw(&Text { shadow: Some(shadow), ..plain.clone() }, FRAME).unwrap().pixels,
            );
            let (dx, dy) = ((with.width() - without.width()) / 2, (with.height() - without.height()) / 2);
            let mut soft = 0;
            for y in 0..with.height() {
                for x in 0..with.width() {
                    let now = with.pixel(x, y).unwrap();
                    let is_edge = x == 0 || y == 0 || x == with.width() - 1 || y == with.height() - 1;
                    assert!(!is_edge || now.alpha() == 0, "{style:?} is cut at its edge");
                    soft += usize::from((1..150).contains(&now.alpha()));
                    let there = (x >= dx && x < dx + without.width() && y >= dy)
                        .then(|| without.pixel(x - dx, y - dy))
                        .flatten();
                    // the middle stays in the middle, and what was full stays as it was
                    let near = |there: tiny_skia::PremultipliedColorU8| {
                        let off = [(there.red(), now.red()), (there.green(), now.green()), (there.blue(), now.blue())];
                        off.iter().all(|(there, now)| there.abs_diff(*now) <= 3)
                    };
                    assert!(there.is_none_or(|there| there.alpha() < 255 || near(there)), "{style:?}");
                }
            }
            assert!(soft > 2000, "{style:?} has {soft} soft pixels");
        }
    }

    #[test]
    fn a_smaller_frame_shows_the_same_smaller() {
        let fonts = fonts();
        let size = |frame| {
            let pixels = fonts.draw(&Style::Label.text("Harbour at dusk"), frame).unwrap().pixels;
            (f64::from(pixels.width()), f64::from(pixels.height()))
        };
        let (large, small) = (size((1080, 1920)), size((540, 960)));
        assert!((large.0 / 2.0 - small.0).abs() <= 4.0 && (large.1 / 2.0 - small.1).abs() <= 4.0);
    }

    #[test]
    fn what_no_font_has_is_left_out_and_told() {
        let fonts = fonts();
        let drawn = fonts.draw(&Style::Title.text("Go 🎉🎉 now"), FRAME).unwrap();
        assert_eq!(drawn.missing, "🎉");
        assert_eq!(drawn.pixels, fonts.draw(&Style::Title.text("Go now"), FRAME).unwrap().pixels);
    }
}
