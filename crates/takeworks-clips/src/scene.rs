//! What was heard and seen in the long video.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use takeworks_speech::Phrase;

use crate::{Error, Result};

/// Silence before the sound that was listened to, so that the first word is not missed.
const LEAD: f64 = 0.3;

/// One word, and when it is said in the long video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// The second it starts.
    pub start: f64,
    /// The second it ends.
    pub end: f64,
    /// The word, with its punctuation.
    pub text: String,
}

/// The words of a video, from what was heard after 0.3 seconds of silence.
pub fn words(heard: Vec<Phrase>) -> Result<Vec<Word>> {
    let mut words: Vec<Word> = Vec::new();
    for Phrase { start, end, text } in heard {
        let (start, end) = ((start - LEAD).max(0.0), (end - LEAD).max(0.0));
        match words.last_mut() {
            Some(last) if !text.contains(|c: char| c.is_alphanumeric() || c == '_') => last.text += &text,
            _ => words.push(Word { start, end: end.max(start + 0.06), text }),
        }
    }
    if words.len() < 20 { Err(Error::TooFewWords) } else { Ok(words) }
}

/// The largest face at one moment, in pixels of the video.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(from = "[f64; 5]", into = "[f64; 5]")]
pub struct Face {
    /// The second.
    pub at: f64,
    /// Left edge.
    pub left: f64,
    /// Upper edge.
    pub top: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl From<[f64; 5]> for Face {
    fn from([at, left, top, width, height]: [f64; 5]) -> Self {
        Self { at, left, top, width, height }
    }
}

impl From<Face> for [f64; 5] {
    fn from(Face { at, left, top, width, height }: Face) -> Self {
        [at, left, top, width, height]
    }
}

/// What the long video looks like.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Width in pixels.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
    /// Seconds.
    pub duration: f64,
    /// The faces, in order.
    pub faces: Vec<Face>,
    /// The lowest line to show. Subtitles that are in the picture already are below it.
    pub bottom: f64,
}

impl Scene {
    /// A video in which nobody looked for faces.
    pub fn plain(width: f64, height: f64, duration: f64) -> Self {
        Self { width, height, duration, faces: Vec::new(), bottom: height }
    }

    /// Reads what the program that finds faces prints when it looks twice a second. `None`: something else.
    pub fn read(printed: &[u8]) -> Option<Self> {
        #[derive(Deserialize)]
        struct Printed {
            w: f64,
            h: f64,
            duration: f64,
            faces: Vec<Face>,
            /// Second, upper and lower edge of every line of text.
            texts: Vec<[f64; 3]>,
        }
        let Printed { w, h, duration, faces, texts } = serde_json::from_slice(printed).ok()?;
        let low: Vec<[f64; 3]> = texts.into_iter().filter(|text| text[1] > h * 0.7).collect();
        let moments: BTreeSet<u64> = low.iter().map(|text| text[0].to_bits()).collect();
        let looks = (duration / 2.0).max(1.0);
        let mut bottom = h;
        if moments.len() as f64 > looks * 0.25 {
            bottom = (percentile(low.iter().map(|text| text[1]).collect(), 0.1) - 8.0).max(h * 0.7);
        }
        Some(Self { width: w, height: h, duration, faces, bottom })
    }
}

/// The value below which this share of the values is. Zero without any.
pub(crate) fn percentile(mut values: Vec<f64>, share: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    let Some(last) = values.len().checked_sub(1) else { return 0.0 };
    let at = last as f64 * share;
    let low = values[at as usize];
    low + (values[(at as usize + 1).min(last)] - low) * at.fract()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_belongs_to_the_word_before() {
        let mut heard: Vec<Phrase> =
            (0..20).map(|n| Phrase { start: f64::from(n), end: f64::from(n) + 0.5, text: format!("w{n}") }).collect();
        heard.insert(1, Phrase { start: 0.5, end: 0.6, text: "!".into() });
        let words = words(heard.clone()).unwrap();
        assert_eq!((words.len(), words[0].text.as_str(), words[0].start), (20, "w0!", 0.0));
        assert!((words[1].start - 0.7).abs() < 1e-9);
        heard.truncate(10);
        assert!(matches!(super::words(heard), Err(Error::TooFewWords)));
    }

    #[test]
    fn subtitles_in_the_picture_are_left_out() {
        let scene = |texts: &str| {
            Scene::read(
                format!(r#"{{"w":1920,"h":1000,"duration":10,"faces":[[0,1,2,3,4]],"texts":[{texts}]}}"#).as_bytes(),
            )
        };
        assert_eq!(scene("[0,800,850]").unwrap().bottom, 1000.0);
        let often = scene("[0,800,850],[2,810,850],[4,100,150]").unwrap();
        assert_eq!((often.bottom, often.faces[0].height), (793.0, 4.0));
        assert_eq!(Scene::read(b"no"), None);
    }
}
