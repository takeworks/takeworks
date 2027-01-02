//! Sounds put on a timeline by hand. Any stretch of the result can be made on its own, so a player gets what it asks
//! for at once, however long the video is.

use std::{
    fs::File,
    io::{self, BufWriter, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

use takeworks_programs::{Run, arguments};

use crate::{Error, RATE, Result, Stop, even::even, page::STEP};

/// Samples of one channel over which a sound comes and goes at a cut, so that nothing clicks: 4 ms.
const SOFT: u64 = 192;
/// Samples of one channel for a picture.
pub const PICTURE: u64 = 1600;
/// Short fade at the edges of a bleep, so nothing clicks: 10 ms.
const BLEEP_FADE: f64 = 0.010;
/// Frequency of the gentle tone a bleep plays.
const BLEEP_HZ: f64 = 1000.0;
/// Level of that tone, clear without clipping.
const BLEEP_LEVEL: f64 = 0.18;
/// Samples of one channel that are made at a time.
const CHUNK: u64 = 48_000;
/// Bytes before the first sample of a file from [`header`].
pub const HEADER: u64 = 44;

/// A sound file on the disk, read only where it is needed.
#[derive(Debug)]
pub struct WavFile {
    file: File,
    data: u64,
    /// Samples of one channel.
    count: u64,
    rate: u32,
}

impl WavFile {
    /// Opens a file with two channels and 16 bits a sample.
    pub fn open(path: &Path) -> Result<Self> {
        let bad = || Error::bad_file(path, "not a wav file with two channels");
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut start = [0; 12];
        file.read_exact(&mut start)?;
        if &start[..4] != b"RIFF" || &start[8..] != b"WAVE" {
            return Err(bad());
        }
        let (mut at, mut rate) = (12, None);
        loop {
            let mut head = [0; 8];
            file.seek(SeekFrom::Start(at))?;
            file.read_exact(&mut head).map_err(|_| bad())?;
            let length = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
            match &head[..4] {
                b"fmt " => {
                    let mut format = [0; 16];
                    file.read_exact(&mut format).map_err(|_| bad())?;
                    if format[2..4] != [2, 0] || format[14..16] != [16, 0] {
                        return Err(bad());
                    }
                    rate = Some(u32::from_le_bytes([format[4], format[5], format[6], format[7]]));
                }
                b"data" => {
                    let rate = rate.filter(|rate| *rate > 0).ok_or_else(bad)?;
                    return Ok(Self { data: at + 8, count: length.min(size - at - 8) / 4, rate, file });
                }
                _ => {}
            }
            at += 8 + length + length % 2;
        }
    }

    /// Its length.
    #[expect(clippy::cast_precision_loss, reason = "a file is not that long")]
    pub fn seconds(&self) -> f64 {
        self.count as f64 / f64::from(self.rate)
    }

    /// Samples from one moment on. After its end there is silence.
    fn read(&mut self, from: u64, count: u64) -> io::Result<Vec<[i16; 2]>> {
        let length = |count: u64| usize::try_from(count).unwrap_or(0);
        let there = self.count.saturating_sub(from).min(count);
        let mut bytes = vec![0; length(there * 4)];
        self.file.seek(SeekFrom::Start(self.data + from * 4))?;
        self.file.read_exact(&mut bytes)?;
        let samples = bytes.as_chunks::<4>().0.iter();
        let mut samples: Vec<_> =
            samples.map(|s| [i16::from_le_bytes([s[0], s[1]]), i16::from_le_bytes([s[2], s[3]])]).collect();
        samples.resize(length(count), [0; 2]);
        Ok(samples)
    }
}

/// A stretch of a sound file with its place. Everything is counted in samples of one channel, 48000 a second.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    /// The file. One that is not there yet is silent.
    pub file: PathBuf,
    /// Where it begins in the video.
    pub start: u64,
    /// Where it begins in the file.
    pub from: u64,
    /// How long it is.
    pub length: u64,
    /// 1 is as loud as the file.
    pub volume: f64,
    /// The volume at each [`PICTURE`], when it changes. Between two of them it goes straight.
    pub volumes: Option<Arc<[f64]>>,
    /// How long it takes to come in.
    pub fade_in: u64,
    /// How long it takes to go away.
    pub fade_out: u64,
    /// How long it takes to come in with an equal-power curve (at a transition).
    pub blend_in: u64,
    /// How long it takes to go away with an equal-power curve (at a transition).
    pub blend_out: u64,
    /// Whether the part before it ends with the sample before its first one, so the cut is not heard.
    pub goes_on: bool,
    /// The same for the part after it.
    pub is_continued: bool,
    /// How loud it may be at each hundredth of a second of the video.
    pub envelope: Option<Arc<[f32]>>,
}

impl Part {
    #[expect(clippy::cast_precision_loss, reason = "a video is not that long")]
    fn gain(&self, at: u64) -> f64 {
        let ramp = |done: u64, length: u64| if done >= length { 1.0 } else { (done as f64 + 0.5) / length as f64 };
        let equal_power = |done: u64, length: u64| {
            if done >= length {
                1.0
            } else {
                (std::f64::consts::FRAC_PI_2 * ((done as f64 + 0.5) / length as f64)).sin()
            }
        };
        let soft = SOFT.min(self.length / 4);
        let coming_soft = if self.goes_on || self.blend_in > 0 { 0 } else { soft };
        let going_soft = if self.is_continued || self.blend_out > 0 { 0 } else { soft };
        let coming = ramp(at, self.fade_in.max(coming_soft)) * equal_power(at, self.blend_in);
        let rem = self.length - 1 - at;
        let going = ramp(rem, self.fade_out.max(going_soft)) * equal_power(rem, self.blend_out);
        let volume = self.volumes.as_ref().map_or(self.volume, |volumes| straight(volumes, PICTURE, at));
        volume * coming * going * self.envelope.as_ref().map_or(1.0, |envelope| allowed(envelope, self.start + at))
    }
}

/// The value of an envelope at a sample of the video, on the straight line between two of its steps.
fn allowed(envelope: &[f32], at: u64) -> f64 {
    straight(envelope, STEP as u64, at)
}

/// The value at a sample between two steps.
#[expect(clippy::cast_precision_loss, reason = "a video is not that long")]
fn straight<T: Copy + Into<f64>>(values: &[T], step: u64, at: u64) -> f64 {
    let value = |i: u64| {
        let i = usize::try_from(i).unwrap_or(usize::MAX).min(values.len().saturating_sub(1));
        values.get(i).copied().map_or(1.0, Into::into)
    };
    let (i, part) = (at / step, (at % step) as f64 / step as f64);
    value(i) * (1.0 - part) + value(i + 1) * part
}

/// A stretch of the finished sound replaced by a gentle 1 kHz tone or clean silence.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bleep {
    /// First sample of the video to redact.
    pub start: u64,
    /// Sample after the last one to redact.
    pub end: u64,
    /// A gentle 1 kHz tone, or silence.
    pub tone: bool,
}

/// All the sound of a video.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Arrangement {
    /// The stretches, in any order.
    pub parts: Vec<Part>,
    /// Length of the video in samples of one channel.
    pub length: u64,
    /// Stretches of the finished mix replaced by a bleep, whatever is heard under them.
    pub bleeps: Vec<Bleep>,
}

/// Its files, opened once.
struct Open<'a>(&'a Arrangement, Vec<Option<WavFile>>);

impl Arrangement {
    fn open(&self) -> Open<'_> {
        Open(self, self.parts.iter().map(|part| WavFile::open(&part.file).ok()).collect())
    }

    /// The bytes of a sound file with all of it, before the first sample.
    pub fn header(&self) -> [u8; HEADER as usize] {
        let data = u32::try_from(self.length * 4).unwrap_or(u32::MAX - 36);
        let rate = RATE as u32;
        let mut header = [0; HEADER as usize];
        let fields: [(usize, &[u8]); 10] = [
            (0, b"RIFF"),
            (4, &(data + 36).to_le_bytes()),
            (8, b"WAVEfmt \x10\0\0\0\x01\0\x02\0"),
            (24, &rate.to_le_bytes()),
            (28, &(rate * 4).to_le_bytes()),
            (32, &[4, 0]),
            (34, &[16, 0]),
            (36, b"data"),
            (40, &data.to_le_bytes()),
            (44, b""),
        ];
        for (at, bytes) in fields {
            header[at..at + bytes.len()].copy_from_slice(bytes);
        }
        header
    }

    /// Bytes of a sound file with all of it.
    pub fn bytes(&self) -> u64 {
        HEADER + self.length * 4
    }

    /// Some of the bytes of that file, from `from` up to but not including `to`.
    pub fn read(&self, from: u64, to: u64) -> Result<Vec<u8>> {
        let to = to.min(self.bytes());
        let mut bytes = self.header().get(from.min(HEADER) as usize..to.min(HEADER) as usize).unwrap_or(&[]).to_vec();
        if to > HEADER {
            let from = from.max(HEADER) - HEADER;
            let (first, last) = (from / 4, (to - HEADER).div_ceil(4));
            let samples = self.open().mix(first, last - first)?;
            let all: Vec<u8> = samples
                .iter()
                .flatten()
                .flat_map(|sample| ((sample * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes())
                .collect();
            let skipped = (from - first * 4) as usize;
            bytes.extend_from_slice(&all[skipped..skipped + (to - HEADER - from) as usize]);
        }
        Ok(bytes)
    }

    /// Writes all of it at the loudness video sites ask for.
    pub fn write(&self, target: &Path, stop: &Stop) -> Result<()> {
        let raw = target.with_extension("raw");
        let written = self.write_raw(&raw, stop).and_then(|loudest| {
            let input = arguments!["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", &raw];
            if loudest > 1e-4 {
                // the filter refuses what is louder than a file can be
                let quieter = format!("volume={:.6},", (0.5 / loudest).min(1.0));
                return even(input, &quieter, target, stop);
            }
            // silence has no loudness
            Ok(Run::ffmpeg([input, arguments!["-c:a", "pcm_s16le", target]].concat()).wait(stop).map(drop)?)
        });
        let _ = std::fs::remove_file(raw);
        written
    }

    /// Sounds together may be louder than a sound file with 16 bits can say, so these have 32.
    fn write_raw(&self, target: &Path, stop: &Stop) -> Result<f64> {
        let (mut file, mut open) = (BufWriter::new(File::create(target)?), self.open());
        let (mut at, mut loudest) = (0, 0.0_f64);
        while at < self.length {
            stop.check()?;
            let count = CHUNK.min(self.length - at);
            for sample in open.mix(at, count)?.iter().flatten() {
                loudest = loudest.max(sample.abs());
                file.write_all(&(*sample as f32).to_le_bytes())?;
            }
            at += count;
        }
        file.flush()?;
        Ok(loudest)
    }
}

impl Open<'_> {
    fn mix(&mut self, from: u64, count: u64) -> Result<Vec<[f64; 2]>> {
        let mut mixed = vec![[0.0; 2]; count as usize];
        for (part, file) in self.0.parts.iter().zip(&mut self.1) {
            let (start, end) = (part.start.max(from), (part.start + part.length).min(from + count));
            let (Some(file), true) = (file.as_mut(), start < end) else { continue };
            let inside = start - part.start;
            let samples = file.read(part.from + inside, end - start)?;
            for ((to, sample), at) in mixed[(start - from) as usize..].iter_mut().zip(samples).zip(inside..) {
                let gain = part.gain(at) / 32768.0;
                to[0] += f64::from(sample[0]) * gain;
                to[1] += f64::from(sample[1]) * gain;
            }
        }
        for bleep in &self.0.bleeps {
            redact(&mut mixed, from, *bleep);
        }
        Ok(mixed)
    }
}

/// Replaces the stretch of `mixed` that falls inside `bleep` with its tone or silence, with short fades at the edges.
#[expect(clippy::cast_precision_loss, reason = "a video is not that long")]
fn redact(mixed: &mut [[f64; 2]], from: u64, bleep: Bleep) {
    let (start, end) = (bleep.start.max(from), bleep.end.min(from + mixed.len() as u64));
    if start >= end || bleep.end <= bleep.start {
        return;
    }
    let rate = f64::from(RATE);
    let (first, last) = (bleep.start as f64 / rate, bleep.end as f64 / rate);
    let fade = BLEEP_FADE.min((last - first) / 3.0).max(0.001);
    for at in start..end {
        let t = at as f64 / rate;
        let env = ((t - first) / fade).min((last - t) / fade).clamp(0.0, 1.0);
        let tone = if bleep.tone { BLEEP_LEVEL * (std::f64::consts::TAU * BLEEP_HZ * t).sin() } else { 0.0 };
        for channel in &mut mixed[(at - from) as usize] {
            *channel = *channel * (1.0 - env) + tone * env;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Wav, wav::write_stereo};

    const SECOND: u64 = 48_000;

    fn part(file: &Path, start: u64, from: u64, length: u64) -> Part {
        Part { file: file.into(), start, from, length, volume: 1.0, ..Part::default() }
    }

    fn samples(arrangement: &Arrangement) -> Vec<i16> {
        let bytes = arrangement.read(HEADER, u64::MAX).unwrap();
        bytes.as_chunks::<2>().0.iter().map(|sample| i16::from_le_bytes(*sample)).collect()
    }

    #[test]
    fn every_stretch_is_the_same_as_the_whole() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("a.wav");
        write_stereo(&file, &(0..96_000).map(|i| [f64::from(i % 1000) / 2000.0, -0.25]).collect()).unwrap();
        let fades = Part { fade_in: 5000, fade_out: 9000, ..part(&file, 30_000, 1000, 50_000) };
        let all =
            Arrangement { parts: vec![part(&file, 0, 7, 60_000), fades], length: 2 * SECOND, ..Arrangement::default() };
        let whole = all.read(0, u64::MAX).unwrap();
        assert_eq!(whole.len() as u64, all.bytes());
        for (from, to) in [(0, 10), (3, 47), (44, 48), (45, 90_001), (130_003, 130_004), (380_000, 999_999)] {
            assert_eq!(all.read(from, to).unwrap(), whole[from as usize..(to as usize).min(whole.len())], "{from}");
        }
        let copy = home.path().join("b.wav");
        std::fs::write(&copy, whole).unwrap();
        assert_eq!(Wav::read(&copy).unwrap().samples.len(), 4 * SECOND as usize);
        assert_eq!(WavFile::open(&copy).unwrap().seconds(), 2.0);
    }

    #[test]
    fn a_split_is_not_heard_and_a_cut_does_not_click() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("a.wav");
        write_stereo(&file, &vec![[0.5, 0.5]; 96_000]).unwrap();
        let one = Arrangement { parts: vec![part(&file, 0, 0, SECOND)], length: SECOND, ..Arrangement::default() };
        let first = Part { is_continued: true, ..part(&file, 0, 0, 20_000) };
        let second = Part { goes_on: true, ..part(&file, 20_000, 20_000, SECOND - 20_000) };
        let split = Arrangement { parts: vec![first, second], length: SECOND, ..Arrangement::default() };
        assert_eq!(samples(&one), samples(&split));

        let cut = [part(&file, 0, 0, 20_000), part(&file, 20_000, 50_000, SECOND - 20_000)];
        let cut = samples(&Arrangement { parts: cut.into(), length: SECOND, ..Arrangement::default() });
        let largest = cut.windows(3).map(|w| (i32::from(w[2]) - i32::from(w[0])).abs()).max().unwrap();
        assert!(largest < 200 && cut[40_000].abs() < 200, "{largest}");
        assert_eq!(cut[20_000], 16383, "it is as loud as the file elsewhere");
    }

    #[test]
    fn volume_and_fades_are_exact() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("a.wav");
        write_stereo(&file, &vec![[0.5, 0.5]; 48_000]).unwrap();
        let quiet = Part { volume: 0.5, fade_in: 12_000, fade_out: 24_000, ..part(&file, 0, 0, SECOND) };
        let heard = samples(&Arrangement { parts: vec![quiet], length: SECOND, ..Arrangement::default() });
        let at = |sample: usize| f64::from(heard[sample * 2]) / 16384.0;
        assert!(
            (at(6000) - 0.25).abs() < 0.001 && (at(18_000) - 0.5).abs() < 0.001 && (at(36_000) - 0.25).abs() < 0.001
        );
        // one that changes goes straight from picture to picture
        let volumes: std::sync::Arc<[f64]> = (0..=30).map(|picture| f64::from(picture) / 30.0).collect();
        let rising = Part { volumes: Some(volumes), ..part(&file, 0, 0, SECOND) };
        let heard = samples(&Arrangement { parts: vec![rising], length: SECOND, ..Arrangement::default() });
        let at = |sample: usize| f64::from(heard[sample * 2]) / 16384.0;
        assert!([4000, 12_000, 24_800, 47_000].iter().all(|i| (at(*i) - *i as f64 / 48_000.0).abs() < 0.001));
        // what is not there is silent
        let missing = Arrangement {
            parts: vec![part(&home.path().join("no.wav"), 0, 0, SECOND)],
            length: 100,
            ..Arrangement::default()
        };
        assert_eq!(samples(&missing), [0; 200]);
    }

    #[test]
    fn a_bleep_replaces_only_its_stretch_with_a_gentle_tone_or_silence() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("speech.wav");
        // 3 seconds of a 300 Hz tone at 0.35, clearly different from the 1000 Hz bleep.
        let hum = |i: u64| (std::f64::consts::TAU * 300.0 * i as f64 / 48_000.0).sin() * 0.35;
        write_stereo(&file, &(0..3 * SECOND).map(|i| [hum(i), hum(i)]).collect()).unwrap();
        let bleeps =
            vec![Bleep { start: 24_000, end: 48_000, tone: true }, Bleep { start: 72_000, end: 96_000, tone: false }];
        let mix = Arrangement { parts: vec![part(&file, 0, 0, 3 * SECOND)], length: 3 * SECOND, bleeps };
        let heard = samples(&mix);
        assert_eq!(heard.len(), 6 * SECOND as usize, "the length and the sync stay exact");
        let hz = |from: u64, to: u64| {
            let left: Vec<i16> = heard[(from as usize * 2)..(to as usize * 2)].iter().step_by(2).copied().collect();
            let crossings = left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
            crossings as f64 / ((to - from) as f64 / 48_000.0)
        };
        let rms = |from: u64, to: u64| {
            let left: Vec<i16> = heard[(from as usize * 2)..(to as usize * 2)].iter().step_by(2).copied().collect();
            let sum: f64 = left.iter().map(|v| (f64::from(*v) / 32768.0).powi(2)).sum();
            (sum / left.len() as f64).sqrt()
        };
        assert!((hz(4_800, 19_200) - 300.0).abs() < 15.0, "before the bleep it is unchanged");
        assert!((hz(28_800, 43_200) - 1000.0).abs() < 20.0, "the bleep is a 1000 Hz tone");
        assert!(rms(28_800, 43_200) > 0.08 && rms(28_800, 43_200) < 0.25);
        assert!(rms(76_800, 91_200) < 0.001, "the mute bleep is clean silence");
        assert!((hz(105_600, 134_400) - 300.0).abs() < 15.0, "after it the sound is back");
        // a player reading in small pieces hears exactly the same, also across the edges
        let whole = mix.read(0, u64::MAX).unwrap();
        for (from, to) in
            [(0, 30), (44, 44 + 44), (HEADER + 95_990, HEADER + 96_010), (HEADER + 48_000, HEADER + 48_010)]
        {
            let piece = mix.read(from, to).unwrap();
            assert_eq!(piece, whole[from as usize..(to as usize).min(whole.len())], "{from}");
        }
    }

    #[test]
    fn it_is_written_at_the_usual_loudness() {
        let home = tempfile::tempdir().unwrap();
        let (file, target) = (home.path().join("a.wav"), home.path().join("mix.wav"));
        let tone = |i: u32| (f64::from(i) * 0.06).sin() * 0.7;
        write_stereo(&file, &(0..5 * 48_000).map(|i| [tone(i), tone(i)]).collect()).unwrap();
        // three at once are louder than a file can say
        let parts = vec![part(&file, 0, 0, 5 * SECOND); 3];
        Arrangement { parts, length: 5 * SECOND, ..Arrangement::default() }.write(&target, &Stop::default()).unwrap();
        let words = arguments!["-hide_banner", "-i", &target, "-af", "ebur128", "-f", "null", "-"];
        let printed = Run::new("ffmpeg", words).wait(&Stop::default()).unwrap().errors;
        let loudness = printed.rsplit_once("I:").unwrap().1.split_whitespace().next().unwrap().parse::<f64>().unwrap();
        assert!((loudness + 14.0).abs() < 1.0, "{loudness}");
        assert_eq!(Wav::read(&target).unwrap().samples.len(), 10 * SECOND as usize);

        Arrangement { parts: Vec::new(), length: SECOND, ..Arrangement::default() }
            .write(&target, &Stop::default())
            .unwrap();
        assert!(Wav::read(&target).unwrap().samples.iter().all(|sample| *sample == 0));
        assert!(!target.with_extension("raw").exists());
    }

    #[test]
    fn equal_power_blend_keeps_level_steady_and_combines_with_own_fades() {
        use std::f64::consts::TAU;
        let home = tempfile::tempdir().unwrap();
        let (file_a, file_b) = (home.path().join("a.wav"), home.path().join("b.wav"));
        let tone = |freq: f64| {
            (0..2 * SECOND)
                .map(|i| {
                    let v = 0.5 * (TAU * freq * i as f64 / SECOND as f64).sin();
                    [v, v]
                })
                .collect()
        };
        // Two uncorrelated tones (400 Hz & 900 Hz): equal-power crossfade keeps total RMS flat.
        write_stereo(&file_a, &tone(400.0)).unwrap();
        write_stereo(&file_b, &tone(900.0)).unwrap();
        let blend = 16 * PICTURE; // 25,600 samples = 533.3 ms
        let cut = SECOND;
        let half = blend / 2;
        let a = Part { blend_out: blend, ..part(&file_a, 0, 0, cut + half) };
        let b = Part { blend_in: blend, ..part(&file_b, cut - half, cut - half, cut + half) };
        let mix = Arrangement { parts: vec![a.clone(), b.clone()], length: 2 * SECOND, ..Arrangement::default() };
        let pcm = samples(&mix);
        let left: Vec<f64> = pcm.iter().step_by(2).map(|s| f64::from(*s) / 32768.0).collect();
        let rms = |slice: &[f64]| (slice.iter().map(|s| s * s).sum::<f64>() / slice.len() as f64).sqrt();
        let steady = rms(&left[10_000..20_000]);
        // Every 10 ms (480-sample) window across the crossing stays within 5% of steady-state RMS.
        let cross_start = (cut - half) as usize;
        let cross_end = (cut + half) as usize;
        for window in left[cross_start..cross_end].as_chunks::<480>().0 {
            let r = rms(window);
            assert!((r - steady).abs() / steady < 0.05, "window rms {r:.4} drifted from {steady:.4}");
        }
        // Single part midpoint gain equals sin(pi/4) = 1/sqrt(2).
        let mid_gain = a.gain(cut);
        assert!((mid_gain - std::f64::consts::FRAC_1_SQRT_2).abs() < 0.001, "mid_gain={mid_gain}");
        // Own fade multiplies smoothly with equal-power blend without a click.
        let combined = Part { fade_out: 24_000, ..a };
        let at_mid = combined.gain(cut);
        assert!(at_mid < mid_gain && at_mid > 0.0, "combined mid gain={at_mid}");
        assert!(combined.gain(combined.length - 1) < 0.001);
    }
}
