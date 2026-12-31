//! Takes a finished mix apart, for people who go on in another editor.

use std::{
    fs,
    path::{Path, PathBuf},
};

use takeworks_programs::{Run, Stop, arguments};

use crate::{
    Result,
    program::samples,
    voice::Settings,
    wav::{Wav, write},
};

const VOICE: &str = "highpass=f=75,acompressor=threshold=-20dB:ratio=2.5:attack=8:release=120";
/// The voice with reverb, in `build`.
pub(crate) const SPACIOUS_VOICE: &str = "voice-vang";
/// Below this a track is silent.
const SILENT: f64 = 1e-3;

/// One track of a mix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stem {
    /// The narrator.
    Voice,
    /// Already lowered while the narrator speaks.
    Music,
    /// Sound effects.
    Effects,
    /// The mix itself, for old videos whose tracks were not kept.
    Everything,
}

/// Writes the tracks of the mix in `build` to `target` and says how many channels each has. Added
/// together they are as loud as the video at every moment. A video without effects has no track for
/// them.
///
/// Videos mixed before 2026-12-27 have a single channel, and so do their tracks.
pub fn split_mix(build: &Path, target: impl Fn(Stem) -> PathBuf, stop: &Stop) -> Result<Vec<(Stem, usize)>> {
    let track = |name: &str| build.join(format!("{name}.wav"));
    if !["voice", "bed", "fx", "pre", "mix"].iter().all(|name| track(name).is_file()) {
        let whole = target(Stem::Everything);
        fs::copy(track("mix"), &whole)?;
        return Ok(vec![(Stem::Everything, Wav::read(&whole)?.channels)]);
    }
    let after = Wav::read(&track("mix"))?;
    // with reverb the video has another voice than the one that was recorded
    let settings = build.parent().map(Settings::read).and_then(Result::ok).unwrap_or_default();
    let spacious = settings.reverb.is_some() && track(SPACIOUS_VOICE).is_file();
    let voice = if spacious { SPACIOUS_VOICE } else { "voice" };
    // a single channel is quieter than the same sound in both
    let is_single = Wav::read(&track(voice))?.channels == 1;
    let voice_volume = if is_single { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
    let length = Wav::read(&track("bed"))?.frames().count();
    let gains = Gains::new(&Wav::read(&track("pre"))?, &after);
    let last = after.channels - 1;
    let is_stereo = after.frames().any(|frame| (level(frame[0]) - level(frame[last])).abs() > SILENT);
    let (volume, single) = if is_stereo { (".44", "") } else { (".62", ",pan=mono|c0=.5*c0+.5*c1") };
    let duck = "sidechaincompress=threshold=.03:ratio=2.5:attack=30:release=450";
    // one command for each track: three outputs of one graph can make ffmpeg wait for itself forever
    let tracks = [
        (Stem::Voice, vec![voice], format!("[0]{VOICE},volume={voice_volume:.5}[o]")),
        (
            Stem::Music,
            vec!["bed", voice],
            // ffmpeg drops the end of the music when either sound ends first, so neither may end
            format!("[1]{VOICE},apad[k];[0]volume={volume},apad[b];[b][k]{duck}{single},atrim=end_sample={length}[o]"),
        ),
        (Stem::Effects, vec!["fx"], format!("[0]anull{single}[o]")),
    ];
    let mut written = Vec::new();
    for (stem, inputs, filter) in tracks {
        let channels = if is_stereo || stem == Stem::Voice { Wav::read(&track(inputs[0]))?.channels } else { 1 };
        let mut words: Vec<_> = inputs.iter().flat_map(|name| arguments!["-i", track(name)]).collect();
        words.extend(arguments!["-filter_complex", filter, "-map", "[o]", "-ar", "48000", "-f", "f32le", "-"]);
        let mut sound = samples(&Run::ffmpeg(words).wait(stop)?.output);
        for (i, frame) in sound.chunks_mut(channels).enumerate() {
            let gain = gains.at(i) as f32;
            frame.iter_mut().for_each(|sample| *sample *= gain);
        }
        let loudest = sound.iter().fold(0.0_f32, |loudest, sample| loudest.max(sample.abs()));
        if stem != Stem::Effects || f64::from(loudest) >= SILENT {
            write(&target(stem), channels as u16, sound.len(), sound.into_iter().map(f64::from))?;
            written.push((stem, channels));
        }
    }
    Ok(written)
}

fn level(sample: i16) -> f64 {
    f64::from(sample) / 32768.0
}

/// How much louder the last step of the mix made each moment. That step also holds back loud moments,
/// so one gain for the whole video would leave the tracks too quiet, or let them distort.
struct Gains(Vec<f64>);

impl Gains {
    /// Samples between two gains.
    const STEP: usize = 480;
    /// How many steps to each side count for a gain: 50 ms.
    const REACH: usize = 5;
    /// The loudest that all tracks together may get.
    const LOUDEST: f64 = 0.97;

    fn new(before: &Wav, after: &Wav) -> Self {
        // for each step: before with after, before with itself, and the loudest sample before
        let mut steps: Vec<(f64, f64, f64)> = Vec::new();
        for (i, (a, b)) in before.frames().zip(after.frames()).enumerate() {
            if i % Self::STEP == 0 {
                steps.push((0.0, 0.0, 0.0));
            }
            let Some((both, alone, peak)) = steps.last_mut() else { continue };
            for channel in 0..a.len().max(b.len()) {
                let (a, b) = (level(a[channel % a.len()]), level(b[channel % b.len()]));
                *both += a * b;
                *alone += a * a;
                *peak = a.abs().max(*peak);
            }
        }
        let (both, alone) = steps.iter().fold((0.0, 0.0), |sum, step| (sum.0 + step.0, sum.1 + step.1));
        let overall = both / f64::max(alone, 1e-9);
        // where it is almost silent, the gain of the whole video counts
        let little = f64::max(alone / steps.len().max(1) as f64 * 1e-3, 1e-9);
        let gain = |i: usize| {
            let (mut both, mut alone) = (overall * little, little);
            let first = i.saturating_sub(Self::REACH);
            for (k, step) in steps.iter().enumerate().take(i + Self::REACH + 1).skip(first) {
                let distance = k.abs_diff(i) as f64 / (Self::REACH + 1) as f64;
                let weight = 0.5 + 0.5 * (std::f64::consts::PI * distance).cos();
                both += weight * step.0;
                alone += weight * step.1;
            }
            // the steps next to this one use its gain too
            let near = &steps[i.saturating_sub(1)..(i + 2).min(steps.len())];
            let peak = near.iter().fold(1e-6, |peak, step| step.2.max(peak));
            (both / alone).clamp(0.0, Self::LOUDEST / peak)
        };
        Self((0..steps.len()).map(gain).collect())
    }

    /// The gain of a sample. It moves in a straight line from the middle of one step to the next.
    fn at(&self, sample: usize) -> f64 {
        let Some(last) = self.0.len().checked_sub(1) else { return 1.0 };
        let place = (sample as f64 / Self::STEP as f64 - 0.5).clamp(0.0, last as f64);
        let (from, part) = (place as usize, place.fract());
        self.0[from] + (self.0[(from + 1).min(last)] - self.0[from]) * part
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{mix::join, signal::sine, wav::write_mono, wav::write_stereo};

    fn read(file: &Path) -> (usize, Vec<Vec<f64>>) {
        let wav = Wav::read(file).unwrap();
        (wav.channels, wav.frames().map(|frame| frame.iter().map(|s| level(*s)).collect()).collect())
    }

    /// The first moment with a sound, in samples.
    fn start(sound: &[Vec<f64>]) -> usize {
        sound.iter().position(|frame| frame.iter().any(|s| s.abs() > 0.004)).unwrap()
    }

    #[test]
    fn tracks_start_and_end_with_the_video_and_are_as_loud() {
        std::thread::scope(|threads| {
            threads.spawn(|| check(false));
            threads.spawn(|| check(true));
        });
    }

    fn check(has_reverb: bool) {
        let folder = tempfile::tempdir().unwrap();
        let build = &folder.path().join("build");
        fs::create_dir(build).unwrap();
        let count = 8 * 48_000;
        let from = |start: usize, i: usize, tone: f64| if i >= start { tone } else { 0.0 };
        let time = |i: usize| i as f64 / 48_000.0;
        // a voice in short words, each with a hard beginning, which the last step of the mix holds back
        let voice: Vec<f64> = (0..count)
            .map(|i| from(48_000, i, sine(200.0, time(i)) * (0.03 + 0.9 * (-(time(i) % 0.5) * 60.0).exp())))
            .collect();
        let music = (0..count).map(|i| [250.0, 330.0].map(|tone| from(24_000, i, 0.12 * sine(tone, time(i)))));
        let noise =
            (0..count).map(|i| [from(96_000, i, if i < 120_000 { 0.2 * sine(900.0, time(i)) } else { 0.0 }); 2]);
        write_mono(&build.join("voice.wav"), &voice).unwrap();
        write_stereo(&build.join("bed.wav"), &music.collect()).unwrap();
        write_stereo(&build.join("fx.wav"), &noise.collect()).unwrap();
        let mut heard = build.join("voice.wav");
        if has_reverb {
            fs::write(folder.path().join("video.json"), r#"{"reverb": -14}"#).unwrap();
            heard = build.join(format!("{SPACIOUS_VOICE}.wav"));
            let room = |i: usize, s: f64| [0.9 * s + from(50_000, i, 0.05 * sine(130.0, time(i))), 0.9 * s];
            write_stereo(&heard, &voice.iter().enumerate().map(|(i, s)| room(i, *s)).collect()).unwrap();
        }
        join(build, &heard, &Stop::default()).unwrap();

        let file = |stem: Stem| build.join(format!("{stem:?}.wav"));
        let written = split_mix(build, file, &Stop::default()).unwrap();
        assert_eq!(written, [(Stem::Voice, 1 + usize::from(has_reverb)), (Stem::Music, 2), (Stem::Effects, 2)]);
        let mut sum = vec![[0.0; 2]; count];
        for ((stem, _), begins) in written.into_iter().zip([48_000, 24_000, 96_000]) {
            let (channels, sound) = read(&file(stem));
            assert_eq!(sound.len(), count, "{stem:?}");
            assert!(start(&sound).abs_diff(begins) < 48, "{stem:?} starts at {}", start(&sound));
            for (sum, frame) in sum.iter_mut().zip(&sound) {
                (0..2).for_each(|side| sum[side] += frame[side % channels]);
            }
        }
        let (_, video) = read(&build.join("mix.wav"));
        let power = |part: &mut dyn Iterator<Item = f64>| part.map(|s| s * s).sum::<f64>();
        let decibels =
            10.0 * (power(&mut sum.iter().flatten().copied()) / power(&mut video.iter().flatten().copied())).log10();
        assert!(decibels.abs() < 1.0, "{decibels} dB");
        assert!(sum.iter().flatten().all(|sample| sample.abs() < 1.0));
    }
}
