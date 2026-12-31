//! Runs the embedded MediaPipe Selfie Segmentation ONNX model for non-macOS systems.
//!
//! Model: MediaPipe Selfie Segmentation (Apache-2.0, `model/LICENSE`).

use std::{io::Cursor, sync::Arc, thread};

use tract_onnx::{prelude::*, tract_hir::infer::Factoid};

use crate::{Error, Result, vision::RawMask};

/// Square input and output side expected by the MediaPipe Selfie Segmentation model.
const SIDE: usize = 256;

/// Input tensor layout detected from the ONNX graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Nchw,
    Nhwc,
}

/// The embedded person-segmentation model, ready to run on RGB frames.
#[derive(Clone)]
pub struct Model {
    runnable: Arc<TypedRunnableModel<TypedModel>>,
    layout: Layout,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Model")
    }
}

impl Model {
    /// Loads and optimizes the embedded ONNX model.
    pub fn new() -> Result<Self> {
        let mut bytes = Cursor::new(include_bytes!("../model/selfie_segmenter.onnx"));
        let onnx = tract_onnx::onnx().with_ignore_output_shapes(true);
        let mut proto = onnx.proto_model_for_read(&mut bytes).map_err(|e| Error::Model(format!("{e:#}")))?;
        // Intermediate value_info carries a symbolic `batch_size` that blocks static batch=1 inference.
        if let Some(graph) = &mut proto.graph {
            graph.value_info.clear();
        }
        let raw = onnx.model_for_proto_model(&proto).map_err(|e| Error::Model(format!("{e:#}")))?;
        let layout = detect_layout(&raw);
        let shape = match layout {
            Layout::Nchw => [1, 3, SIDE, SIDE],
            Layout::Nhwc => [1, SIDE, SIDE, 3],
        };
        let runnable = raw
            .with_input_fact(0, f32::fact(shape).into())
            .and_then(|model| model.into_optimized())
            .and_then(|model| model.into_runnable())
            .map_err(|e| Error::Model(format!("{e:#}")))?;
        Ok(Self { runnable: Arc::new(runnable), layout })
    }

    /// Segments a batch of RGB24 frames of size `(width, height)` across worker threads.
    pub(crate) fn segment_many(&self, frames: &[Vec<u8>], (width, height): (u32, u32)) -> Result<Vec<RawMask>> {
        if frames.len() <= 1 {
            return frames.iter().map(|frame| self.segment_one(frame, (width, height))).collect();
        }
        let workers = (thread::available_parallelism().map_or(2, usize::from) / 2).clamp(1, 4);
        let chunk = frames.len().div_ceil(workers);
        let parts: Vec<Result<Vec<RawMask>>> = thread::scope(|scope| {
            let handles: Vec<_> = frames
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter().map(|frame| self.segment_one(frame, (width, height))).collect::<Result<Vec<_>>>()
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| handle.join().unwrap_or_else(|_| Err(Error::Model("worker panicked".into()))))
                .collect()
        });
        Ok(parts.into_iter().collect::<Result<Vec<_>>>()?.concat())
    }

    /// Segments a single RGB24 frame of size `(width, height)` into a 256×256 grayscale mask.
    pub(crate) fn segment_one(&self, rgb: &[u8], (width, height): (u32, u32)) -> Result<RawMask> {
        let tensor = build_input(rgb, (width as usize, height as usize), self.layout)
            .map_err(|e| Error::Model(e.to_string()))?;
        let outputs = self.runnable.run(tvec!(tensor.into())).map_err(|e| Error::Model(e.to_string()))?;
        let output = outputs.first().ok_or_else(|| Error::Model("model produced no output".into()))?;
        let slice = output.as_slice::<f32>().map_err(|e| Error::Model(e.to_string()))?;
        let shape = output.shape();
        let data = extract_mask(slice, shape)?;
        Ok(RawMask { width: SIDE as u32, height: SIDE as u32, data })
    }
}

/// Checks whether the ONNX model input has channels first (`[N, 3, H, W]`) or last (`[N, H, W, 3]`).
fn detect_layout(model: &InferenceModel) -> Layout {
    if let Ok(fact) = model.input_fact(0)
        && fact.shape.rank().concretize() == Some(4)
        && let Some(dim) = fact.shape.dim(3).and_then(|d| d.concretize())
        && dim.to_i64().ok() == Some(3)
    {
        return Layout::Nhwc;
    }
    Layout::Nchw
}

/// Bilinearly resizes an RGB24 frame to 256×256 and rescales to `[0.0, 1.0]`.
fn build_input(rgb: &[u8], (width, height): (usize, usize), layout: Layout) -> TractResult<Tensor> {
    let mut data = vec![0.0_f32; 3 * SIDE * SIDE];
    let plane = SIDE * SIDE;
    let scale_x = width as f32 / SIDE as f32;
    let scale_y = height as f32 / SIDE as f32;
    for y in 0..SIDE {
        let sy = ((y as f32 + 0.5) * scale_y - 0.5).clamp(0.0, (height - 1) as f32);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(height - 1);
        let fy = sy - y0 as f32;
        for x in 0..SIDE {
            let sx = ((x as f32 + 0.5) * scale_x - 0.5).clamp(0.0, (width - 1) as f32);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(width - 1);
            let fx = sx - x0 as f32;
            let i00 = (y0 * width + x0) * 3;
            let i10 = (y0 * width + x1) * 3;
            let i01 = (y1 * width + x0) * 3;
            let i11 = (y1 * width + x1) * 3;
            let idx = y * SIDE + x;
            for c in 0..3 {
                let top = f32::from(rgb[i00 + c]) * (1.0 - fx) + f32::from(rgb[i10 + c]) * fx;
                let bot = f32::from(rgb[i01 + c]) * (1.0 - fx) + f32::from(rgb[i11 + c]) * fx;
                let value = (top * (1.0 - fy) + bot * fy) / 255.0;
                match layout {
                    Layout::Nchw => data[c * plane + idx] = value,
                    Layout::Nhwc => data[idx * 3 + c] = value,
                }
            }
        }
    }
    let shape = match layout {
        Layout::Nchw => [1, 3, SIDE, SIDE],
        Layout::Nhwc => [1, SIDE, SIDE, 3],
    };
    Tensor::from_shape(&shape, &data)
}

/// Smoothly sharpens raw model probabilities so dark clothing stays solid while edges stay soft.
fn sharpen(prob: f32) -> u8 {
    let t = ((prob - 0.15) / (0.68 - 0.15)).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    (s * 255.0).round() as u8
}

/// Converts a `[1, 1, 256, 256]`, `[1, 256, 256, 1]`, or 2-channel probability output into a 256×256 byte mask.
fn extract_mask(values: &[f32], shape: &[usize]) -> Result<Vec<u8>> {
    let pixels = SIDE * SIDE;
    if values.len() == pixels {
        return Ok(values.iter().map(|&v| sharpen(v)).collect());
    }
    // 2-channel output: foreground is channel 1
    if values.len() == pixels * 2 {
        let channels_last = shape.last().copied() == Some(2);
        let mut mask = Vec::with_capacity(pixels);
        for i in 0..pixels {
            let fg = if channels_last { values[i * 2 + 1] } else { values[pixels + i] };
            mask.push(sharpen(fg));
        }
        return Ok(mask);
    }
    Err(Error::Model(format!("unexpected output shape {shape:?}")))
}
