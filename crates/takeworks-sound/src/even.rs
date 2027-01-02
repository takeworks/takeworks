//! Brings sounds a person put together to the loudness video sites ask for, and keeps the balance they set.

use std::{collections::HashMap, ffi::OsString, path::Path};

use crate::{
    Result, Stop,
    mix::{adjust, measure},
};

/// What `loudnorm` can reach with one gain for all of it: the loudness, the loudest peak and how far quiet and loud are
/// apart. Beyond that it turns quiet parts up and loud ones down.
const LOUDNESS: f64 = -14.0;
const PEAK: f64 = -1.5;
const APART: f64 = 11.0;
/// Decibels the peaks may be over the limit. What is more would be heard as pressed, so the whole stays quieter.
const PRESSED: f64 = 6.0;

/// `input`: what `ffmpeg` needs to read the sound. `first`: filters that come before, each with a comma after it.
pub(crate) fn even(input: Vec<OsString>, first: &str, target: &Path, stop: &Stop) -> Result<()> {
    let measured = measure(input.clone(), first, target, stop)?;
    match gain(&measured) {
        Some(gain) => {
            // between two samples a peak can be higher than both, so it is looked for on four times as many
            let limit = 10_f64.powf(PEAK / 20.0);
            let limited = format!(
                "{first}volume={gain:.3}dB,aresample=192000,alimiter=limit={limit:.4}:attack=5:release=80:level=0:latency=1"
            );
            adjust(input, &limited, target, stop)
        }
        None => crate::mix::level_measured(input, first, &measured, target, stop),
    }
}

/// The one gain for all of it in decibels, where `loudnorm` would not keep to one.
fn gain(measured: &HashMap<String, String>) -> Option<f64> {
    let value = |name: &str| measured.get(name)?.parse::<f64>().ok().filter(|value| value.is_finite());
    let (loudness, peak, apart) = (value("input_i")?, value("input_tp")?, value("input_lra")?);
    let gain = LOUDNESS - loudness;
    let keeps_to_one = apart <= APART && peak + gain <= PEAK;
    (!keeps_to_one).then(|| gain.min(PEAK + PRESSED - peak))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Arrangement, Part, signal::Stereo, wav::Wav, wav::write_stereo};

    /// How loud these seconds are, in decibels.
    fn loud(sound: &[f64], from: usize, to: usize) -> f64 {
        let part = &sound[from * 48_000..to * 48_000];
        10.0 * (part.iter().map(|sample| sample * sample).sum::<f64>() / part.len() as f64).log10()
    }

    fn written(home: &Path, level: impl Fn(u32) -> f64) -> (Vec<f64>, Vec<f64>) {
        let (file, target) = (home.join("a.wav"), home.join("mix.wav"));
        let sound: Stereo = (0..20 * 48_000).map(|i| [(f64::from(i) * 0.06).sin() * level(i / 48_000); 2]).collect();
        write_stereo(&file, &sound).unwrap();
        let length = 20 * 48_000;
        let whole = Part { file, from: 0, start: 0, length, volume: 1.0, ..Part::default() };
        Arrangement { parts: vec![whole], length, ..Arrangement::default() }.write(&target, &Stop::default()).unwrap();
        let mixed = Wav::read(&target).unwrap();
        assert_eq!(mixed.samples.len(), 40 * 48_000);
        (sound.iter().map(|sample| sample[0]).collect(), mixed.mono())
    }

    #[test]
    fn a_quiet_beginning_stays_as_quiet_as_it_was_set() {
        let home = tempfile::tempdir().unwrap();
        let (before, after) = written(home.path(), |second| if second < 10 { 0.02 } else { 0.3 });
        let apart = |sound: &[f64]| loud(sound, 12, 19) - loud(sound, 1, 9);
        assert!((apart(&before) - apart(&after)).abs() < 0.3, "{} became {}", apart(&before), apart(&after));
    }

    #[test]
    fn a_short_loud_noise_is_held_and_moves_nothing_else() {
        let home = tempfile::tempdir().unwrap();
        let (_, after) = written(home.path(), |second| if second == 10 { 0.9 } else { 0.05 });
        assert!((loud(&after, 2, 9) - loud(&after, 13, 19)).abs() < 0.2);
        assert!(after.iter().all(|sample| sample.abs() <= 0.86));
    }
}
