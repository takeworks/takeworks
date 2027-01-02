//! The sound of a page an agent drew, taken apart so that its scenes can be cut: what belongs to the pictures, and
//! the music that runs on. The music steps back again for whoever speaks at that moment in the new order.

use std::{fs, path::Path};

use serde_json::Value;
use takeworks_programs::{Run, arguments};

use crate::{
    Result, Stop,
    program::samples,
    stems::SPACIOUS_VOICE,
    voice::{Settings, read_json},
    wav::{Wav, write_stereo},
};

/// The voice as the mix has it.
const VOICE: &str = "highpass=f=75,acompressor=threshold=-20dB:ratio=2.5:attack=8:release=120";
/// How loud the music is in the mix.
const MUSIC: f64 = 0.44;
/// The same for each side in mixes made before 2026-12-27.
const SINGLE_MUSIC: f64 = 0.31;
/// Samples of one channel for each value of a [`Loudness`]: a hundredth of a second.
pub(crate) const STEP: usize = 480;
/// From here on the music steps back, and how much of what is above is taken away.
const THRESHOLD: f64 = 0.03;
const RATIO: f64 = 2.5;
/// How much of a mix the parts may leave over and still be its parts. Real ones leave up to 0.08, a mix with an effect
/// or with music that is not in them 0.39 and more.
const MOST_LEFT: f64 = 0.15;
/// How fast it steps back and comes again, as parts of the way in one step.
const ATTACK: f64 = 0.736;
const RELEASE: f64 = 0.085;

/// How loud the voice of a page is, a hundred times a second.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Loudness(Vec<f32>);

impl Loudness {
    /// Reads what [`split_page`] wrote. Without a file nobody speaks.
    pub fn read(file: &Path) -> Self {
        Self(read_json(file).unwrap_or_default())
    }

    /// The level at a sample of the page.
    pub fn at(&self, sample: u64) -> f64 {
        usize::try_from(sample / STEP as u64).ok().and_then(|at| self.0.get(at)).copied().map_or(0.0, f64::from)
    }
}

/// How loud the music may be at each step, when the voice is this loud.
pub fn stepping_back(voice: impl Iterator<Item = f64>) -> Vec<f32> {
    let mut power = 0.0_f64;
    let gain = |level: f64| {
        let part = if level * level > power { ATTACK } else { RELEASE };
        power += (level * level - power) * part;
        let over = power.sqrt() / THRESHOLD;
        if over > 1.0 { over.powf(1.0 / RATIO - 1.0) as f32 } else { 1.0 }
    };
    voice.map(gain).collect()
}

/// Where the parts of a page's sound go.
#[derive(Debug, Clone, Copy)]
pub struct PageParts<'a> {
    /// Voice and effects, or everything.
    pub sound: &'a Path,
    /// The voice alone.
    pub voice: &'a Path,
    /// The effects alone.
    pub effects: &'a Path,
    /// The music, not lowered.
    pub music: &'a Path,
    /// How loud the voice is.
    pub loudness: &'a Path,
}

/// Takes the sound in `build` apart. False: it is one single sound, because the parts of this video were not kept or
/// it is cut from another one. Then all of it goes with the pictures.
///
/// Old videos may only have the voice and the music next to the mix. Those are taken when both together really are
/// that mix, so nothing gets lost and nothing is taken for something else.
pub fn split_page(build: &Path, to: PageParts, stop: &Stop) -> Result<bool> {
    let track = |name: &str| build.join(format!("{name}.wav"));
    let is_there = |names: &[&str]| names.iter().all(|name| track(name).is_file());
    let whole = || -> Result<bool> {
        let words = arguments!["-i", track("mix"), "-ac", "2", "-ar", "48000", "-c:a", "pcm_s16le", to.sound];
        Run::ffmpeg(words).wait(stop)?;
        for left in [to.voice, to.effects, to.music, to.loudness] {
            let _ = fs::remove_file(left);
        }
        Ok(false)
    };
    let has_effects = || read_json::<Vec<Value>>(&build.join("effects.json")).is_ok_and(|list| !list.is_empty());
    if !is_there(&["voice", "bed", "mix"]) || !is_there(&["fx"]) && has_effects() {
        return whole();
    }
    let settings = build.parent().map(Settings::read).and_then(Result::ok).unwrap_or_default();
    let spacious = settings.reverb.is_some() && track(SPACIOUS_VOICE).is_file();
    let voice = if spacious { SPACIOUS_VOICE } else { "voice" };
    let read = |words: Vec<std::ffi::OsString>, filter: &str| -> Result<Vec<[f64; 2]>> {
        let more = arguments!["-af", filter, "-ar", "48000", "-ac", "2", "-f", "f32le", "-"];
        let sound = samples(&Run::ffmpeg([words, more].concat()).wait(stop)?.output);
        Ok(sound.as_chunks::<2>().0.iter().map(|frame| frame.map(f64::from)).collect())
    };
    let stereo = "aformat=channel_layouts=stereo";
    let mut speech = read(arguments!["-i", track(voice)], &format!("{VOICE},{stereo}"))?;
    let mut noises = if is_there(&["fx"]) { read(arguments!["-i", track("fx")], stereo)? } else { Vec::new() };
    let mut music = read(arguments!["-i", track("bed")], stereo)?;

    // the mix listens to the voice before it is put on two channels, which makes a single one quieter
    let single = if Wav::read(&track(voice))?.channels == 1 { std::f64::consts::SQRT_2 } else { 1.0 };
    let loudness: Vec<f32> = speech
        .chunks(STEP)
        .map(|part| {
            let sum: f64 = part.iter().flatten().map(|sample| sample * sample).sum();
            ((sum / (part.len() * 2) as f64).sqrt() * single) as f32
        })
        .collect();
    let length = speech.len().max(noises.len());
    speech.resize(length, [0.0; 2]);
    noises.resize(length, [0.0; 2]);
    let mix = read(arguments!["-i", track("mix")], stereo)?;
    if is_single(&mix) && !is_single(&music) {
        // the app once mixed both sides of the music into one, and that is how this video sounds
        music.iter_mut().for_each(|side| *side = [(side[0] + side[1]) * SINGLE_MUSIC; 2]);
    } else {
        music.iter_mut().flatten().for_each(|sample| *sample *= MUSIC);
    }
    // the last step of the mix makes everything louder, so that both sound alike in the preview
    let louder = if is_there(&["fx", "pre"]) {
        level(&Wav::read(&track("mix"))?) / level(&Wav::read(&track("pre"))?).max(1e-6)
    } else {
        let gains = stepping_back(loudness.iter().map(|level| f64::from(*level)));
        let silence = [0.0; 2];
        let together = (0..mix.len()).map(|i| {
            let of = |part: &[[f64; 2]]| part.get(i).copied().unwrap_or(silence);
            let (voice, noise, music) = (of(&speech), of(&noises), of(&music));
            let gain = gains.get(i / STEP).copied().map_or(1.0, f64::from);
            [0, 1].map(|side| voice[side] + noise[side] + music[side] * gain)
        });
        let Some(gain) = same_sound(&together.collect::<Vec<_>>(), &mix) else { return whole() };
        gain
    };
    speech.iter_mut().chain(&mut noises).chain(&mut music).flatten().for_each(|sample| *sample *= louder);
    write_stereo(to.voice, &speech)?;
    write_stereo(to.effects, &noises)?;
    for (to, noise) in speech.iter_mut().zip(noises) {
        *to = [to[0] + noise[0], to[1] + noise[1]];
    }
    write_stereo(to.sound, &speech)?;
    write_stereo(to.music, &music)?;
    fs::write(to.loudness, serde_json::to_vec(&loudness).map_err(std::io::Error::other)?)?;
    Ok(true)
}

/// Is the same on both sides?
fn is_single(sound: &[[f64; 2]]) -> bool {
    sound.iter().all(|[left, right]| (left - right).abs() < 1e-4)
}

/// How much louder the second sound is, when both are the same one. What the last step of a mix does to loud moments
/// is allowed for, a sound that is only in one of them is not.
fn same_sound(parts: &[[f64; 2]], whole: &[[f64; 2]]) -> Option<f64> {
    /// Half a second.
    const PIECE: usize = 24_000;
    let mut pieces = Vec::new();
    for (a, b) in parts.chunks(PIECE).zip(whole.chunks(PIECE)) {
        let mut sums = [0.0_f64; 3];
        for (a, b) in a.iter().flatten().zip(b.iter().flatten()) {
            sums = [sums[0] + a * a, sums[1] + a * b, sums[2] + b * b];
        }
        pieces.push(sums);
    }
    let all = pieces.iter().fold([0.0; 3], |all, piece| [0, 1, 2].map(|i| all[i] + piece[i]));
    let usual = all[2] / pieces.len().max(1) as f64;
    // what is left of a piece of the mix when the parts are taken out of it
    let left = |[own, both, there]: &[f64; 3]| there - if *both > 0.0 { both * both / own.max(1e-12) } else { 0.0 };
    let is_same = usual > 0.0 && pieces.iter().all(|piece| left(piece) <= MOST_LEFT * piece[2].max(usual));
    is_same.then(|| all[1] / all[0].max(1e-12))
}

/// The level of all of it together.
fn level(sound: &Wav) -> f64 {
    let sum: f64 = sound.samples.iter().map(|sample| (f64::from(*sample) / 32768.0).powi(2)).sum();
    (sum / sound.samples.len().max(1) as f64).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Arrangement, Part, RATE, mix::join};

    /// A tone that is there in every other half second.
    fn tone(hertz: f64, volume: f64, pauses: bool) -> Vec<[f64; 2]> {
        (0..RATE as usize * 6)
            .map(|i| {
                let t = i as f64 / RATE;
                let is_on = !pauses || ((t * 2.0) as usize).is_multiple_of(2);
                [(t * hertz * std::f64::consts::TAU).sin() * volume * f64::from(u8::from(is_on)); 2]
            })
            .collect()
    }

    #[test]
    fn the_parts_together_sound_like_the_mix() {
        let folder = tempfile::tempdir().unwrap();
        let build = folder.path().join("build");
        fs::create_dir(&build).unwrap();
        let at = |name: &str| build.join(name);
        write_stereo(&at("voice.wav"), &tone(300.0, 0.3, true)).unwrap();
        write_stereo(&at("bed.wav"), &tone(1900.0, 0.3, false)).unwrap();
        write_stereo(&at("fx.wav"), &tone(700.0, 0.0, false)).unwrap();
        let stop = Stop::default();
        join(&build, &at("voice.wav"), &stop).unwrap();
        let (sound, music, loudness) = (at("page.wav"), at("clip-page-music.wav"), at("page-loudness.json"));
        let (speech, effects) = (at("speech.wav"), at("effects.wav"));
        let to = PageParts { sound: &sound, voice: &speech, effects: &effects, music: &music, loudness: &loudness };
        assert!(split_page(&build, to, &stop).unwrap());
        let sum = |files: [&Path; 2]| {
            let [a, b] = files.map(|file| Wav::read(file).unwrap().samples);
            a.into_iter().zip(b).map(|(a, b)| i32::from(a) + i32::from(b)).collect::<Vec<_>>()
        };
        let both = Wav::read(&sound).unwrap().samples;
        assert!(sum([&speech, &effects]).iter().zip(&both).all(|(sum, both)| (sum - i32::from(*both)).abs() <= 2));

        let length = RATE as u64 * 6;
        let whole = |file: &Path| Part { file: file.into(), length, volume: 1.0, ..Part::default() };
        let voice = Loudness::read(&loudness);
        let steps = (0..length).step_by(STEP).map(|at| voice.at(at));
        let music = Part { envelope: Some(stepping_back(steps).into()), ..whole(&music) };
        let mixed = Arrangement { parts: vec![whole(&sound), music], length, ..Arrangement::default() };
        mixed.write(&at("again.wav"), &stop).unwrap();

        // the same in each tenth of a second, whether somebody speaks or not
        let (first, again) = (Wav::read(&at("mix.wav")).unwrap(), Wav::read(&at("again.wav")).unwrap());
        for (i, (a, b)) in first.samples.chunks(9600).zip(again.samples.chunks(9600)).enumerate() {
            let level = |part: &[i16]| {
                let sum: f64 = part.iter().map(|sample| f64::from(*sample).powi(2)).sum();
                (sum / part.len() as f64).sqrt()
            };
            let decibels = 20.0 * (level(a).max(30.0) / level(b).max(30.0)).log10();
            assert!(decibels.abs() < 2.0, "{decibels:.1} dB away after {i} tenths of a second");
        }

        // an old video with the voice and the music next to the mix has parts too, as loud as before
        let before = level(&Wav::read(to.music).unwrap());
        for lost in ["pre.wav", "fx.wav"] {
            fs::remove_file(at(lost)).unwrap();
            assert!(split_page(&build, to, &stop).unwrap(), "without {lost}");
            let now = level(&Wav::read(to.music).unwrap());
            assert!((now / before - 1.0).abs() < 0.1, "{now} instead of {before}");
        }

        // but not when something is in the mix that is in none of them, or when they belong to another mix
        let is_single = || {
            assert!(!split_page(&build, to, &stop).unwrap());
            assert!(![to.voice, to.effects, to.music, to.loudness].iter().any(|file| file.exists()));
            assert_eq!(Wav::read(&sound).unwrap().channels, 2);
        };
        fs::write(at("effects.json"), r#"[{"t": 1, "name": "whoosh", "volume": 0.5}]"#).unwrap();
        is_single();
        fs::remove_file(at("effects.json")).unwrap();
        let bell: Vec<[f64; 2]> = tone(700.0, 0.2, false)
            .into_iter()
            .enumerate()
            .map(|(i, x)| if (96_000..120_000).contains(&i) { x } else { [0.0; 2] })
            .collect();
        write_stereo(&at("fx.wav"), &bell).unwrap();
        join(&build, &at("voice.wav"), &stop).unwrap();
        for lost in ["pre.wav", "fx.wav"] {
            fs::remove_file(at(lost)).unwrap();
        }
        is_single();
        write_stereo(&at("fx.wav"), &tone(700.0, 0.0, false)).unwrap();
        join(&build, &at("voice.wav"), &stop).unwrap();
        for lost in ["pre.wav", "fx.wav"] {
            fs::remove_file(at(lost)).unwrap();
        }
        write_stereo(&at("bed.wav"), &tone(1700.0, 0.3, false)).unwrap();
        is_single();

        // the app once mixed both sides of the music into one
        let (left, right) = (tone(500.0, 0.2, false), tone(900.0, 0.2, false));
        let sides: Vec<[f64; 2]> = left.iter().zip(&right).map(|(a, b)| [a[0], b[0]]).collect();
        write_stereo(&at("bed.wav"), &sides).unwrap();
        write_stereo(&at("voice.wav"), &tone(300.0, 0.0, false)).unwrap();
        let old: Vec<[f64; 2]> = sides.iter().map(|[a, b]| [(a + b) * 0.31 * 2.0; 2]).collect();
        write_stereo(&at("mix.wav"), &old).unwrap();
        assert!(split_page(&build, to, &stop).unwrap());
        let [now, then] = [to.music, &at("mix.wav")].map(|file| Wav::read(file).unwrap().samples);
        assert!(now.iter().zip(&then).all(|(a, b)| (i32::from(*a) - i32::from(*b)).abs() < 40));

        // a video whose parts were not kept has one sound
        fs::remove_file(at("bed.wav")).unwrap();
        is_single();
    }
}
