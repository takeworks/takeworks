//! A picture to draw on: boxes, text and other pictures.

use std::sync::Arc;

use tiny_skia::{
    Color, FillRule, FilterQuality, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke,
    Transform,
};

use crate::text::{Face, Fonts, Line};

/// A colour, as in `0xF8B91A`.
pub(crate) type Rgb = u32;

/// How something appears: its size and how solid it is.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    pub scale: f64,
    pub alpha: f64,
}

impl Look {
    pub(crate) const PLAIN: Self = Self { scale: 1.0, alpha: 1.0 };

    pub(crate) fn scale(scale: f64) -> Self {
        Self { scale, ..Self::PLAIN }
    }

    pub(crate) fn alpha(alpha: f64) -> Self {
        Self { alpha, ..Self::PLAIN }
    }

    fn is_visible(self) -> bool {
        self.alpha > 0.01 && self.scale > 0.02
    }
}

/// A rounded box.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Panel {
    pub width: f64,
    pub height: f64,
    pub radius: f64,
    pub color: Rgb,
    /// A thin line around it.
    pub border: Option<Rgb>,
}

/// One line of text.
#[derive(Debug, Clone)]
pub(crate) struct Text {
    line: Arc<Line>,
    pub size: f32,
    pub color: Rgb,
    /// How far a dark edge reaches around the letters.
    pub edge: f32,
}

impl Text {
    pub(crate) fn new(fonts: &Fonts, face: Face, words: &str, size: f32, color: Rgb) -> Self {
        Self { line: fonts.line(face, words), size, color, edge: 0.0 }
    }

    pub(crate) fn sized(self, size: f32) -> Self {
        Self { size, ..self }
    }

    pub(crate) fn edge(self, edge: f32) -> Self {
        Self { edge, ..self }
    }

    /// Left, upper, right and lower end of the letters, from the baseline at the left.
    pub(crate) fn ink(&self) -> [f32; 4] {
        let scale = self.scale();
        let Some(bounds) = self.line.path.as_ref().map(Path::bounds) else { return [0.0; 4] };
        [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(|side| side * scale)
    }

    /// Pixels from the top of the line to the baseline.
    pub(crate) fn ascent(&self) -> f32 {
        (self.line.ascent * self.scale()).ceil()
    }

    /// Pixels from the baseline to the end of the line.
    fn descent(&self) -> f32 {
        (self.line.descent * self.scale()).ceil()
    }

    /// Pixels a line takes, with a little room.
    pub(crate) fn height(&self) -> f32 {
        self.ascent() + self.descent() + 2.0 * self.edge + 4.0
    }

    fn scale(&self) -> f32 {
        self.size / self.line.units
    }

    /// Where the line starts and ends, with room for the next word.
    pub(crate) fn sides(&self) -> (f32, f32) {
        let [left, _, right, _] = self.ink();
        (left.min(0.0), right.max(self.line.advance * self.scale()))
    }
}

/// A picture to draw on.
#[derive(Debug, Clone)]
pub(crate) struct Canvas {
    pub pixels: Pixmap,
    /// Turns and moves everything that is drawn.
    pub place: Transform,
}

impl Canvas {
    /// An empty picture. A side of zero counts as one.
    pub(crate) fn new(width: u32, height: u32) -> Self {
        // it only fails without a size, or with one far beyond any video
        let pixels = Pixmap::new(width.clamp(1, 16_000), height.clamp(1, 16_000));
        let pixels = pixels.unwrap_or_else(|| unreachable!("sides are between 1 and 16000"));
        Self { pixels, place: Transform::identity() }
    }

    pub(crate) fn filled(width: u32, height: u32, color: Rgb) -> Self {
        let mut canvas = Self::new(width, height);
        canvas.pixels.fill(solid(color, 1.0));
        canvas
    }

    /// Draws with everything turned by some degrees around a point, clockwise.
    pub(crate) fn turned(&mut self, degrees: f32, (x, y): (f64, f64), look: Look, draw: impl FnOnce(&mut Self)) {
        let before = self.place;
        let turn = Transform::from_rotate(degrees).post_scale(look.scale as f32, look.scale as f32);
        self.place = turn.post_translate(x as f32, y as f32).post_concat(before);
        draw(self);
        self.place = before;
    }

    pub(crate) fn fill(&mut self, path: &Path, color: Rgb, alpha: f64, transform: Transform) {
        self.pixels.fill_path(path, &paint(color, alpha), FillRule::Winding, transform.post_concat(self.place), None);
    }

    /// Draws along a path, with round ends and corners.
    pub(crate) fn stroke(&mut self, path: &Path, width: f32, color: Rgb, alpha: f64, transform: Transform) {
        let stroke = Stroke { width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() };
        self.pixels.stroke_path(path, &paint(color, alpha), &stroke, transform.post_concat(self.place), None);
    }

    /// A rectangle with sharp corners.
    pub(crate) fn rectangle(&mut self, (x, y): (f64, f64), (width, height): (f64, f64), color: Rgb, alpha: f64) {
        if let Some(rect) = Rect::from_xywh(x as f32, y as f32, width as f32, height as f32) {
            self.pixels.fill_rect(rect, &paint(color, alpha), self.place, None);
        }
    }

    /// A rounded box around a point.
    pub(crate) fn panel(&mut self, panel: Panel, (x, y): (f64, f64), look: Look) {
        if !look.is_visible() {
            return;
        }
        let Panel { width, height, radius, color, border } = panel;
        let scale = look.scale as f32;
        let transform = Transform::from_scale(scale, scale).post_translate(x as f32, y as f32);
        let mut fill = |inset: f64, color| {
            if let Some(path) = rounded(width - 2.0 * inset, height - 2.0 * inset, radius - inset) {
                self.fill(&path, color, look.alpha, transform);
            }
        };
        if let Some(border) = border {
            fill(0.0, border);
            fill(3.0, color);
        } else {
            fill(0.0, color);
        }
    }

    /// Text with its middle at a point.
    pub(crate) fn text(&mut self, text: &Text, (x, y): (f64, f64), look: Look) {
        let (left, right) = text.sides();
        let middle = ((left + right) / 2.0, (text.descent() - text.ascent()) / 2.0 + 2.0);
        self.letters(text, middle, (x, y), look);
    }

    /// Text with its upper left corner at a point.
    pub(crate) fn text_from(&mut self, text: &Text, (x, y): (f64, f64), alpha: f64) {
        let corner = (text.sides().0 - 4.0, -text.ascent());
        self.letters(text, corner, (x, y), Look::alpha(alpha));
    }

    /// Text with the middle of its letters at a point, however high its line is.
    pub(crate) fn ink(&mut self, text: &Text, (x, y): (f64, f64), look: Look) {
        let (left, right) = text.sides();
        let [_, top, _, bottom] = text.ink();
        self.letters(text, ((left + right) / 2.0, (top + bottom) / 2.0), (x, y), look);
    }

    /// Puts the point `anchor` of a text, counted from its baseline, at a point.
    fn letters(&mut self, text: &Text, anchor: (f32, f32), (x, y): (f64, f64), look: Look) {
        let Some(path) = text.line.path.as_ref().filter(|_| look.is_visible()) else { return };
        let (letters, scale) = (text.scale(), look.scale as f32);
        let transform = Transform::from_scale(letters, letters)
            .post_translate(-anchor.0, -anchor.1)
            .post_scale(scale, scale)
            .post_translate(x as f32, y as f32);
        if text.edge > 0.0 {
            self.stroke(path, text.edge * 2.0 / letters, 0x14_1312, look.alpha, transform);
        }
        self.fill(path, text.color, look.alpha, transform);
    }

    /// Another picture with its middle at a point.
    pub(crate) fn picture(&mut self, picture: &Pixmap, (x, y): (f64, f64), look: Look) {
        if !look.is_visible() {
            return;
        }
        let scale = look.scale as f32;
        let transform = Transform::from_translate(-(picture.width() as f32) / 2.0, -(picture.height() as f32) / 2.0)
            .post_scale(scale, scale)
            .post_translate(x as f32, y as f32);
        let paint = PixmapPaint { opacity: look.alpha as f32, quality: FilterQuality::Bicubic, ..Default::default() };
        self.pixels.draw_pixmap(0, 0, picture.as_ref(), &paint, transform.post_concat(self.place), None);
    }
}

fn solid(color: Rgb, alpha: f64) -> Color {
    let [_, red, green, blue] = color.to_be_bytes();
    Color::from_rgba8(red, green, blue, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn paint(color: Rgb, alpha: f64) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color(solid(color, alpha));
    paint
}

/// A rounded rectangle around the origin.
fn rounded(width: f64, height: f64, radius: f64) -> Option<Path> {
    let (x, y) = (width as f32 / 2.0, height as f32 / 2.0);
    let radius = (radius as f32).clamp(0.0, x.min(y).max(0.0));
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
