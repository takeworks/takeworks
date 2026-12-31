//! Sound files with 16 bits a sample.

use std::{fs, io::Write, path::Path};

use crate::{Error, Result, signal::Stereo};

/// A sound file in memory.
pub struct Wav {
    /// How many sounds play at once.
    pub channels: usize,
    /// Samples a second.
    pub rate: u32,
    /// All channels in turn.
    pub samples: Vec<i16>,
}

impl Wav {
    /// Reads a file with 16 bits a sample.
    pub fn read(file: &Path) -> Result<Self> {
        let bytes = fs::read(file)?;
        Self::parse(&bytes).ok_or_else(|| Error::bad_file(file, "not a 16 bit wav file"))
    }

    fn parse(bytes: &[u8]) -> Option<Self> {
        let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let short = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
        if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut at, mut format) = (12, None);
        loop {
            let (kind, size) = (bytes.get(at..at + 4)?, number(at + 4)? as usize);
            let content = at + 8;
            match kind {
                b"fmt " if short(content + 14)? == 16 => {
                    format = Some((usize::from(short(content + 2)?), number(content + 4)?));
                }
                b"data" => {
                    let (channels, rate) = format.filter(|(channels, rate)| *channels > 0 && *rate > 0)?;
                    // a file that was still being written may promise more than it has
                    let data = &bytes[content..content.saturating_add(size).min(bytes.len())];
                    let samples = data.as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample)).collect();
                    return Some(Self { channels, rate, samples });
                }
                _ => {}
            }
            at = content.checked_add(size)?.checked_add(size % 2)?;
        }
    }

    /// The samples of one moment after another, one for each channel.
    pub fn frames(&self) -> impl Iterator<Item = &[i16]> {
        self.samples.chunks_exact(self.channels)
    }

    /// Both sides put together, from -1 to 1.
    pub fn mono(&self) -> Vec<f64> {
        let average = |frame: &[i16]| frame.iter().map(|s| f64::from(*s)).sum::<f64>() / self.channels as f64 / 32768.0;
        self.frames().map(average).collect()
    }
}

/// Writes samples from -1 to 1, all channels in turn.
pub(crate) fn write(file: &Path, channels: u16, count: usize, samples: impl Iterator<Item = f64>) -> Result<()> {
    write_samples(file, channels, count, samples.map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16))
}

impl Wav {
    /// Writes samples of a sound with 48000 a second, all channels in turn.
    pub fn write(file: &Path, channels: u16, samples: &[i16]) -> Result<()> {
        write_samples(file, channels, samples.len(), samples.iter().copied())
    }
}

fn write_samples(file: &Path, channels: u16, count: usize, samples: impl Iterator<Item = i16>) -> Result<()> {
    let bytes = count * 2;
    let size = u32::try_from(bytes + 36).map_err(|_| Error::bad_file(file, "too long for a wav file"))?;
    let rate = crate::RATE as u32;
    let mut out = Vec::with_capacity(bytes + 44);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(b"\x10\0data");
    out.extend_from_slice(&(size - 36).to_le_bytes());
    out.extend(samples.flat_map(i16::to_le_bytes));
    replace(file, &out)
}

pub(crate) fn write_mono(file: &Path, sound: &[f64]) -> Result<()> {
    write(file, 1, sound.len(), sound.iter().copied())
}

pub(crate) fn write_stereo(file: &Path, sound: &Stereo) -> Result<()> {
    write(file, 2, sound.len() * 2, sound.iter().flatten().copied())
}

/// Writes a file in one go, so stopped work never leaves half of one.
pub(crate) fn replace(file: &Path, content: &[u8]) -> Result<()> {
    let mut new = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(Path::new(".")))?;
    new.write_all(content)?;
    new.persist(file).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_can_be_read() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.wav");
        write_stereo(&file, &vec![[0.5, -0.5], [2.0, -2.0]]).unwrap();
        let wav = Wav::read(&file).unwrap();
        assert_eq!((wav.channels, wav.rate, wav.samples.as_slice()), (2, 48000, &[16383, -16383, 32767, -32767][..]));
        assert_eq!(wav.mono(), [0.0, 0.0]);
    }

    #[test]
    fn damaged_files_are_refused() {
        for bytes in
            [&b""[..], b"RIFF", b"RIFF\0\0\0\0WAVEdata\xff\xff\xff\xff", b"RIFF\0\0\0\0WAVEfmt \xff\xff\xff\xff"]
        {
            assert!(Wav::parse(bytes).is_none());
        }
    }
}
