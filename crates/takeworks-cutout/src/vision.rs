//! Drives the macOS Apple Vision person segmentation helper (`speaker`).

use std::{
    io::{Read, Write},
    path::Path,
    process::{ChildStdin, ChildStdout, Stdio},
};

use takeworks_programs::arguments;

use crate::{
    Error, Result,
    ffmpeg::{Running, spawn},
};

/// A single raw grayscale mask returned by a segmentation backend.
#[derive(Debug, Clone)]
pub(crate) struct RawMask {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

/// Streams BGRA frames to macOS Apple Vision and receives grayscale masks back.
pub(crate) struct Vision {
    input: ChildStdin,
    output: ChildStdout,
    _child: Running,
}

impl Vision {
    /// Starts the Apple Vision helper for frames of `(width, height)`.
    pub(crate) fn start(program: &Path, (width, height): (u32, u32), accurate: bool) -> Result<Self> {
        let mut words = arguments![width.to_string(), height.to_string()];
        if accurate {
            words.push("accurate".into());
        }
        let mut child = spawn(program, words, Stdio::piped(), Stdio::piped(), Stdio::null())?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let running = Running::new(child);
        let (input, output) = pipes.ok_or(Error::Vision("helper pipes unavailable".into()))?;
        Ok(Self { input, output, _child: running })
    }

    /// Segments one BGRA frame of the configured size.
    pub(crate) fn segment(&mut self, bgra: &[u8]) -> Result<RawMask> {
        self.input.write_all(bgra)?;
        self.input.flush()?;
        let mut header = [0_u8; 8];
        self.output.read_exact(&mut header).map_err(|e| Error::Vision(e.to_string()))?;
        let width = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let height = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        if width == 0 || height == 0 || width > 8000 || height > 8000 {
            return Ok(RawMask { width: 16, height: 16, data: vec![0; 256] });
        }
        let mut data = vec![0_u8; (width as usize) * (height as usize)];
        self.output.read_exact(&mut data).map_err(|e| Error::Vision(e.to_string()))?;
        Ok(RawMask { width, height, data })
    }
}
