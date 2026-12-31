//! Turns text into outlines.

use std::{
    collections::HashMap,
    fs,
    path::Path as File,
    sync::{Arc, Mutex, PoisonError},
};

use rustybuzz::ttf_parser::Tag;
use tiny_skia::Path;

use crate::{Error, Result};

/// The fonts of the styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Face {
    /// Be Vietnam Pro, extra bold.
    Bold,
    /// Be Vietnam Pro, medium.
    Medium,
    /// Patrick Hand, as if written by hand.
    Hand,
    /// Phudu, as heavy as it gets, for very large words.
    Poster,
}

/// A line of text, measured in units of its font.
#[derive(Debug)]
pub(crate) struct Line {
    /// The letters, from the baseline at the left. `None`: only spaces.
    pub(crate) path: Option<Path>,
    /// Where the next word would start.
    pub(crate) advance: f32,
    /// How many units the size of the font has.
    pub(crate) units: f32,
    /// Height above the baseline that every line gets.
    pub(crate) ascent: f32,
    /// Height below the baseline that every line gets.
    pub(crate) descent: f32,
}

/// The font files, and every line that was drawn with them.
#[derive(Debug)]
pub struct Fonts {
    bold: Vec<u8>,
    medium: Vec<u8>,
    hand: Vec<u8>,
    poster: Vec<u8>,
    lines: Mutex<HashMap<(Face, String), Arc<Line>>>,
}

impl Fonts {
    /// Reads the fonts in the folder of the app's page scripts.
    pub fn read(folder: &File) -> Result<Self> {
        let read = |name: &str| -> Result<Vec<u8>> {
            let font = fs::read(folder.join(name))?;
            rustybuzz::Face::from_slice(&font, 0).ok_or_else(|| Error::BadFont(name.to_owned()))?;
            Ok(font)
        };
        Ok(Self {
            bold: read("BeVietnamPro-ExtraBold.ttf")?,
            medium: read("BeVietnamPro-Medium.ttf")?,
            hand: read("PatrickHand-Regular.ttf")?,
            poster: read("Phudu.ttf")?,
            lines: Mutex::default(),
        })
    }

    /// One line of text.
    pub(crate) fn line(&self, face: Face, text: &str) -> Arc<Line> {
        let key = (face, text.to_owned());
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.entry(key).or_insert_with(|| Arc::new(self.shape(face, text))).clone()
    }

    /// How wide a line is, up to where the next word would start.
    pub(crate) fn width(&self, face: Face, text: &str, size: f32) -> f32 {
        let line = self.line(face, text);
        line.advance * size / line.units
    }

    /// The largest size, in steps of 2 down from `size`, at which a line is at most this wide. Never below 24.
    pub(crate) fn fit(&self, face: Face, text: &str, size: f32, width: f32) -> f32 {
        let mut size = size;
        while size > 24.0 && self.width(face, text, size) > width {
            size -= 2.0;
        }
        size
    }

    fn shape(&self, face: Face, text: &str) -> Line {
        let data = match face {
            Face::Bold => &self.bold,
            Face::Medium => &self.medium,
            Face::Hand => &self.hand,
            Face::Poster => &self.poster,
        };
        let empty = Line { path: None, advance: 0.0, units: 1.0, ascent: 1.0, descent: 0.0 };
        // it was read once already
        let Some(mut font) = rustybuzz::Face::from_slice(data, 0) else { return empty };
        if face == Face::Poster {
            font.set_variations(&[rustybuzz::Variation { tag: Tag::from_bytes(b"wght"), value: 900.0 }]);
        }
        let (path, advance) = takeworks_text::outline(&font, text);
        Line {
            path,
            advance,
            units: font.units_per_em() as f32,
            ascent: f32::from(font.ascender()),
            descent: -f32::from(font.descender()),
        }
    }
}
