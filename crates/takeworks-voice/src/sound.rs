//! A finished recording.

use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

use crate::Result;

/// Sound with one channel, each sample from -1 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// Samples in a second.
    pub rate: u32,
    /// The samples.
    pub samples: Vec<f32>,
}

impl Sound {
    /// Saves it as a WAV file with 16 bits for each sample.
    pub fn save(&self, path: &Path) -> Result<()> {
        let size = u32::try_from(self.samples.len() * 2).map_err(std::io::Error::other)?;
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(b"RIFF")?;
        file.write_all(&size.saturating_add(36).to_le_bytes())?;
        file.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x01\0")?;
        file.write_all(&self.rate.to_le_bytes())?;
        file.write_all(&(self.rate * 2).to_le_bytes())?;
        file.write_all(b"\x02\0\x10\0data")?;
        file.write_all(&size.to_le_bytes())?;
        for sample in &self.samples {
            file.write_all(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes())?;
        }
        Ok(file.flush()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wav_file_has_its_length_and_samples() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.wav");
        Sound { rate: 24_000, samples: vec![0.0, 1.0, -2.0] }.save(&path).unwrap();
        let file = std::fs::read(path).unwrap();
        assert_eq!((file.len(), &file[..4], &file[24..28]), (50, &b"RIFF"[..], &24_000u32.to_le_bytes()[..]));
        assert_eq!(file[44..], [0, 0, 0xff, 0x7f, 0x01, 0x80]);
    }
}
