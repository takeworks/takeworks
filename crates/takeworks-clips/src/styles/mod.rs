//! What a clip looks like. Every style draws the same plan in its own way.

mod backdrop;
mod cards;
mod color_pop;
mod desk_note;
mod marker;

use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer, images::Image, images::ImageRef};
use tiny_skia::Pixmap;

use crate::{
    Clip, Error, Fonts, HEIGHT, Mask, Result, WIDTH,
    canvas::{Canvas, Look, Rgb, Text},
    text::Face,
};

const YELLOW: Rgb = 0xF8_B91A;
const ORANGE: Rgb = 0xFF_8A3D;
const RED: Rgb = 0xE5_383B;
const BLACK: Rgb = 0x1B_1A19;
const PAPER: Rgb = 0xF6_F5F3;
const GREY: Rgb = 0x8C_8680;
const WHITE: Rgb = 0xFF_FFFF;

/// The middle of the picture, from left to right.
const MIDDLE: f64 = WIDTH as f64 / 2.0;

/// How a clip is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Number cards, a chat, levels or steps, whichever the plan has.
    Cards,
    /// Black and white, with colour while something important is said.
    ColorPop,
    /// Very large words behind the speaker.
    Backdrop,
    /// Notes written by hand.
    DeskNote,
    /// Whole sentences on white paper, marked as they are said.
    Marker,
}

impl Style {
    /// Every style.
    pub const ALL: [Self; 5] = [Self::Cards, Self::ColorPop, Self::Backdrop, Self::DeskNote, Self::Marker];

    /// Its name, as in `#color-pop`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cards => "cards",
            Self::ColorPop => "color-pop",
            Self::Backdrop => "backdrop",
            Self::DeskNote => "desk-note",
            Self::Marker => "marker",
        }
    }

    /// The style with this name.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }

    /// Whether it needs to know where the speaker is.
    pub fn needs_mask(self) -> bool {
        self == Self::Backdrop
    }
}

/// One picture of the long video.
#[derive(Debug, Clone, Copy)]
pub struct Picture<'a> {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Red, green, blue and 255 for every pixel.
    pub pixels: &'a [u8],
}

/// A moment of a clip.
#[derive(Debug, Clone, Copy)]
struct Moment {
    /// Seconds from the start of the clip.
    at: f64,
    /// The second in the long video.
    source: f64,
}

/// How the speaker is framed.
#[derive(Debug, Clone, Copy)]
struct Framing {
    /// Width of the face, as a share of the picture.
    face: f64,
    /// How much closer than that.
    zoom: f64,
    /// How far down the face is, as a share of the picture.
    down: f64,
}

/// A part of a picture: left and upper edge, width and height.
type Crop = (f64, f64, f64, f64);

/// Draws the pictures of a clip.
#[derive(Debug)]
pub struct Painter<'a> {
    clip: &'a Clip,
    fonts: &'a Fonts,
    resizer: Resizer,
}

impl<'a> Painter<'a> {
    /// Gets ready to draw a clip.
    pub fn new(clip: &'a Clip, fonts: &'a Fonts) -> Self {
        Self { clip, fonts, resizer: Resizer::new() }
    }

    /// Draws the moment `at` of the clip, which is the second `source` of the long video. The result has
    /// [`WIDTH`] x [`HEIGHT`] pixels like those of a [`Picture`]. `mask` tells where the speaker is.
    pub fn draw(
        &mut self,
        style: Style,
        picture: Picture<'_>,
        (at, source): (f64, f64),
        mask: Option<&Mask>,
    ) -> Result<Vec<u8>> {
        let now = Moment { at, source };
        let canvas = match style {
            Style::Cards => self.cards(picture, now),
            Style::ColorPop => self.color_pop(picture, now),
            Style::Backdrop => self.backdrop(picture, now, mask),
            Style::DeskNote => self.desk_note(picture, now),
            Style::Marker => self.marker(picture, now),
        }?;
        Ok(canvas.pixels.take())
    }

    /// The speaker, cut out around the face. Returns the part of the picture that was used, too.
    fn speaker(
        &mut self,
        picture: Picture<'_>,
        now: Moment,
        (width, height): (u32, u32),
        framing: Framing,
    ) -> Result<(Canvas, Crop)> {
        let (clip, scene) = (self.clip, &self.clip.scene);
        let shape = f64::from(height) / f64::from(width);
        let wide = (clip.face_width / framing.face / framing.zoom).min(scene.width).min(scene.bottom / shape);
        let high = wide * shape;
        let left = (clip.face_x(now.source) - wide / 2.0).max(0.0).min(scene.width - wide);
        let top = (clip.face_y - high * framing.down).max(0.0).min(scene.bottom - high);
        let crop = (left, top, wide, high);
        let mut canvas = Canvas::new(width, height);
        let from = ImageRef::new(picture.width, picture.height, picture.pixels, PixelType::U8x4)
            .map_err(|_| Error::NoPicture)?;
        self.resize(&from, crop, canvas.pixels.data_mut(), (width, height))?;
        Ok((canvas, crop))
    }

    fn resize(
        &mut self,
        from: &ImageRef<'_>,
        (left, top, wide, high): Crop,
        to: &mut [u8],
        (width, height): (u32, u32),
    ) -> Result<()> {
        let mut to = Image::from_slice_u8(width, height, to, PixelType::U8x4).map_err(|_| Error::NoPicture)?;
        let options = ResizeOptions::new()
            .resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom))
            .use_alpha(false)
            .crop(left, top, wide, high);
        self.resizer.resize(from, &mut to, &options).map_err(|_| Error::NoPicture)
    }

    fn text(&self, face: Face, words: &str, size: f32, color: Rgb) -> Text {
        Text::new(self.fonts, face, words, size, color)
    }

    /// A bold line that is at most this wide.
    fn bold(&self, words: &str, size: f32, width: f32, color: Rgb) -> Text {
        self.text(Face::Bold, words, self.fonts.fit(Face::Bold, words, size, width), color)
    }

    /// A very large line that just fits into this space.
    fn poster(&self, words: &str, (width, height): (f32, f32), color: Rgb) -> Text {
        let text = self.text(Face::Poster, words, 400.0, color);
        let (left, right) = text.sides();
        let [_, top, _, bottom] = text.ink();
        let size = (400.0 * (width / (right - left).max(1.0)).min(height / (bottom - top).max(1.0))).floor();
        text.sized(size)
    }
}

/// Copies a picture onto a larger one, from this line down.
fn put_below(canvas: &mut Canvas, picture: &Pixmap, top: usize) {
    let start = top * WIDTH as usize * 4;
    if let Some(space) = canvas.pixels.data_mut().get_mut(start..start + picture.data().len()) {
        space.copy_from_slice(picture.data());
    }
}

/// How far something is that starts at `start` and takes `length` seconds: quick at first, then slower.
fn ease(at: f64, start: f64, length: f64) -> f64 {
    1.0 - (1.0 - ((at - start) / length).clamp(0.0, 1.0)).powi(4)
}

/// The same, but it goes a little too far and comes back.
fn pop(at: f64, start: f64, length: f64) -> f64 {
    let x = ((at - start) / length).clamp(0.0, 1.0);
    if x > 0.0 { 1.0 + 2.2 * (x - 1.0).powi(3) + 1.2 * (x - 1.0).powi(2) } else { 0.0 }
}

/// Words for a poster.
fn capitals(words: &str) -> String {
    crate::clip::bare(words).to_uppercase()
}

/// A canvas in the size of the video.
fn page(color: Rgb) -> Canvas {
    Canvas::filled(WIDTH, HEIGHT, color)
}

/// Appears in `length` seconds.
fn fade_in(at: f64, start: f64, length: f64) -> Look {
    Look::alpha(ease(at, start, length))
}
