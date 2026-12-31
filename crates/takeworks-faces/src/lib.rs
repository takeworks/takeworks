//! Finds the faces in a video. macOS has a program for this, the other systems use the small model in here.
//!
//! The model is YuNet by Shiqi Yu, under the MIT license (`model/LICENSE`).

use std::{io::Cursor, path::Path, sync::Arc, thread, time::Duration};

use takeworks_programs::{Run, Stop, arguments};
use tract_onnx::prelude::*;

/// The model looks at a square picture. A wide one fills its upper part.
const SIDE: usize = 640;
/// Less than this, and it is more likely a hand or a lamp.
const SURE: f32 = 0.6;
/// Two boxes that share more of their area are the same face.
const SAME: f32 = 0.3;
/// Seconds read at a time, so that a long video does not fill the memory.
const STRETCH: f64 = 10.0;

/// A box in the picture: left, top, width, height.
pub type Area = [f64; 4];

/// The faces at one second of a video, the surest first.
pub type Look = (f64, Vec<Area>);

/// Why no faces could be looked for.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The video could not be read, or the work was called off.
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    /// The model does not run here.
    #[error("the face model does not run: {0}")]
    Model(String),
}

/// The model, ready to look at pictures.
#[derive(Clone)]
pub struct Finder(Arc<TypedRunnableModel<TypedModel>>);

impl std::fmt::Debug for Finder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Finder")
    }
}

impl Finder {
    /// Prepares the model. Takes some tens of milliseconds.
    pub fn new() -> Result<Self, Error> {
        let mut bytes = Cursor::new(include_bytes!("../model/yunet.onnx"));
        let input = f32::fact([1, 3, SIDE, SIDE]).into();
        let model = tract_onnx::onnx()
            .model_for_read(&mut bytes)
            .and_then(|model| model.with_input_fact(0, input))
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable());
        Ok(Self(Arc::new(model.map_err(|e| Error::Model(e.to_string()))?)))
    }

    /// The faces of a video of this size, `rate` times a second.
    pub fn look(&self, video: &Path, size: (u32, u32), rate: u32, stop: &Stop) -> Result<Vec<Look>, Error> {
        self.look_between(video, size, rate, (0.0, f64::INFINITY), stop)
    }

    /// The faces between two seconds of a video or in a photo, `rate` times a second.
    pub fn look_between(
        &self,
        video: &Path,
        (width, height): (u32, u32),
        rate: u32,
        (from, to): (f64, f64),
        stop: &Stop,
    ) -> Result<Vec<Look>, Error> {
        let scale = SIDE as f64 / f64::from(width.max(height));
        let fit = |side: u32| ((f64::from(side) * scale).round() as usize).clamp(2, SIDE);
        let (small_width, small_height) = (fit(width), fit(height));
        let filter = format!("fps={rate},scale={small_width}:{small_height}");
        let mut looks = Vec::new();
        for stretch in 0u32.. {
            let start = from + f64::from(stretch) * STRETCH;
            let length = STRETCH.min(to - start);
            if length <= 0.0 {
                break;
            }
            let mut words = arguments!["-ss", start.to_string(), "-t", length.to_string(), "-i", video];
            words.extend(arguments!["-an", "-vf", &filter, "-f", "rawvideo", "-pix_fmt", "bgr24", "-"]);
            let pixels = Run::ffmpeg(words).patience(Duration::from_secs(120)).wait(stop)?.output;
            let pictures: Vec<&[u8]> = pixels.chunks_exact(small_width * small_height * 3).collect();
            if pictures.is_empty() {
                break;
            }
            let found = self.many(&pictures, small_width)?;
            looks.extend(found.into_iter().enumerate().map(|(i, faces)| {
                let faces = faces.into_iter().map(|face| square(face.map(|side| f64::from(side) / scale)));
                (start + i as f64 / f64::from(rate), faces.collect())
            }));
        }
        Ok(looks)
    }

    /// Looks at several pictures at once, on half of the processors: a video is being made on the others.
    fn many(&self, pictures: &[&[u8]], width: usize) -> Result<Vec<Vec<[f32; 4]>>, Error> {
        let workers = (thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, 4);
        let part = pictures.len().div_ceil(workers);
        let parts: Vec<Result<Vec<_>, Error>> = thread::scope(|scope| {
            let look = |part: &[&[u8]]| part.iter().map(|picture| self.faces(picture, width)).collect();
            let running: Vec<_> = pictures.chunks(part).map(|part| scope.spawn(move || look(part))).collect();
            let broken = |_| Err(Error::Model("it broke off".into()));
            running.into_iter().map(|part| part.join().unwrap_or_else(broken)).collect()
        });
        Ok(parts.into_iter().collect::<Result<Vec<_>, _>>()?.concat())
    }

    /// The faces of a picture whose pixels are blue, green, red.
    fn faces(&self, pixels: &[u8], width: usize) -> Result<Vec<[f32; 4]>, Error> {
        let mut input = vec![0.0; 3 * SIDE * SIDE];
        for (i, pixel) in pixels.as_chunks::<3>().0.iter().enumerate() {
            let place = i / width * SIDE + i % width;
            for (channel, value) in pixel.iter().enumerate() {
                input[channel * SIDE * SIDE + place] = f32::from(*value);
            }
        }
        let run = || -> TractResult<Vec<(f32, [f32; 4])>> {
            let input = Tensor::from_shape(&[1, 3, SIDE, SIDE], &input)?;
            let output = self.0.run(tvec!(input.into()))?;
            let mut found = Vec::new();
            // three sizes of faces, each with how sure it is, whether something is there, and the box
            for (i, step) in [8, 16, 32].into_iter().enumerate() {
                let (sure, there) = (output[i].as_slice::<f32>()?, output[i + 3].as_slice::<f32>()?);
                found.extend(boxes(sure, there, output[i + 6].as_slice::<f32>()?, step));
            }
            Ok(found)
        };
        Ok(without_doubles(run().map_err(|e| Error::Model(e.to_string()))?))
    }
}

/// Reads the answer of the model for one size: a value for every field of a grid.
fn boxes(sure: &[f32], there: &[f32], places: &[f32], step: usize) -> Vec<(f32, [f32; 4])> {
    let (columns, step) = (SIDE / step, step as f32);
    let fields = sure.iter().zip(there).zip(places.as_chunks::<4>().0).enumerate();
    let face = |(i, ((sure, there), place)): (usize, ((&f32, &f32), &[f32; 4]))| {
        let score = (sure.clamp(0.0, 1.0) * there.clamp(0.0, 1.0)).sqrt();
        let [x, y, width, height] = *place;
        let (x, y) = (((i % columns) as f32 + x) * step, ((i / columns) as f32 + y) * step);
        let (width, height) = (width.exp() * step, height.exp() * step);
        (score >= SURE).then_some((score, [x - width / 2.0, y - height / 2.0, width, height]))
    };
    fields.filter_map(face).collect()
}

/// Every face once, the surest first.
fn without_doubles(mut found: Vec<(f32, [f32; 4])>) -> Vec<[f32; 4]> {
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<[f32; 4]> = Vec::new();
    for (_, face) in found {
        if kept.iter().all(|other| shared(other, &face) < SAME) {
            kept.push(face);
        }
    }
    kept
}

/// How much of their area two boxes share, from 0 to 1.
fn shared(a: &[f32; 4], b: &[f32; 4]) -> f32 {
    let across = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let down = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    let both = across.max(0.0) * down.max(0.0);
    both / (a[2] * a[3] + b[2] * b[3] - both)
}

/// The box as macOS gives it: a square from the eyebrows to the chin. The model's reaches up to the hair.
fn square([x, y, width, height]: Area) -> Area {
    let side = height * 0.84;
    [x + width / 2.0 - side / 2.0, y + height * 0.61 - side / 2.0, side, side]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_answer_becomes_boxes() {
        let (mut sure, mut places) = (vec![0.0; 400], vec![0.0; 1600]);
        (sure[21], sure[22]) = (0.9, 0.5);
        places[84..88].copy_from_slice(&[0.5, 0.5, 2f32.ln(), 4f32.ln()]);
        let found = boxes(&sure, &vec![1.0; 400], &places, 32);
        assert_eq!(found.len(), 2, "both are sure enough");
        let expected = [16.0, -16.0, 64.0, 128.0];
        assert!(found[0].1.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01), "{found:?}");
    }

    #[test]
    fn a_face_is_kept_once() {
        let found =
            vec![(0.7, [12.0, 10.0, 50.0, 50.0]), (0.9, [10.0, 10.0, 50.0, 50.0]), (0.8, [300.0, 0.0, 9.0, 9.0])];
        assert_eq!(without_doubles(found), [[10.0, 10.0, 50.0, 50.0], [300.0, 0.0, 9.0, 9.0]]);
    }

    #[test]
    fn a_video_without_people_has_no_faces() {
        let folder = std::env::temp_dir().join(format!("takeworks-faces-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (video, stop) = (folder.join("bars.mp4"), Stop::default());
        let words = arguments!["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=10:d=11", &video];
        Run::ffmpeg(words).wait(&stop).unwrap();
        let looks = Finder::new().unwrap().look(&video, (1280, 720), 1, &stop);
        std::fs::remove_dir_all(&folder).unwrap();
        let looks = looks.unwrap();
        assert!((11..=12).contains(&looks.len()) && looks.iter().all(|(_, faces)| faces.is_empty()), "{looks:?}");
        assert!((looks[10].0 - 10.0).abs() < 0.01, "the second stretch goes on where the first ended");
    }
}
