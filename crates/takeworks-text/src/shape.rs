//! Turns letters into outlines.

use rustybuzz::{
    Face, Feature, UnicodeBuffer,
    ttf_parser::{GlyphId, OutlineBuilder, Tag},
};
use tiny_skia::{Path, PathBuilder};

/// Letters as one outline, in units of the font, from the baseline at the left and with y going down. The second is
/// where the next word would start. `None`: only spaces.
pub fn outline(font: &Face, letters: &str) -> (Option<Path>, f32) {
    spaced(font, letters, 0.0)
}

/// The same with more room after each letter. Marks stay on their letter.
pub(crate) fn spaced(font: &Face, letters: &str, room: f32) -> (Option<Path>, f32) {
    let mut buffer = UnicodeBuffer::new();
    buffer.push_str(letters);
    // two letters that are drawn as one cannot be apart
    let apart = [Tag::from_bytes(b"liga"), Tag::from_bytes(b"clig")].map(|tag| Feature::new(tag, 0, ..));
    let shaped = rustybuzz::shape(font, if room == 0.0 { &[] } else { &apart }, buffer);
    let mut outline = Outline { path: PathBuilder::new(), x: 0.0, y: 0.0 };
    let mut advance = 0.0;
    let mut letter = None;
    for (glyph, place) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
        if letter.replace(glyph.cluster).is_some_and(|before| before != glyph.cluster) {
            advance += room;
        }
        (outline.x, outline.y) = (advance + place.x_offset as f32, place.y_offset as f32);
        let id = GlyphId(u16::try_from(glyph.glyph_id).unwrap_or(0));
        font.outline_glyph(id, &mut outline);
        advance += place.x_advance as f32;
    }
    (outline.path.finish(), advance + if letter.is_some() { room } else { 0.0 })
}

/// Collects outlines, with y going down.
struct Outline {
    path: PathBuilder,
    x: f32,
    y: f32,
}

impl OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x, -self.y - y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x, -self.y - y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.path.quad_to(self.x + x1, -self.y - y1, self.x + x, -self.y - y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (left, up) = (self.x, -self.y);
        self.path.cubic_to(left + x1, up - y1, left + x2, up - y2, left + x, up - y);
    }
    fn close(&mut self) {
        self.path.close();
    }
}
