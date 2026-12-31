//! A song of the user as the music of a video.

use std::path::Path;

use serde::Deserialize;

use crate::{
    RATE, Result, Stop,
    beat::Beats,
    program::decode,
    signal::{Stereo, along, ramp},
};

/// What `song.json` in a video says about its song. Seconds.
#[derive(Debug, Clone, Copy, Deserialize)]
pub(crate) struct SongInVideo {
    pub duration: f64,
    /// The first beat.
    #[serde(rename = "head")]
    pub first_beat: f64,
    pub drop_at: f64,
    /// Between two beats of the song.
    #[serde(rename = "P")]
    pub beat: f64,
    /// Between two beats the pictures follow: slow enough to see.
    #[serde(rename = "U")]
    pub visible_beat: f64,
}

fn decibels(value: f64) -> f64 {
    10_f64.powf(value / 20.0)
}

fn read(file: &Path, filter: Option<&str>, stop: &Stop) -> Result<Vec<[f32; 2]>> {
    let samples = decode(stop, file, &[], (2, RATE as u32), filter)?;
    Ok(samples.as_chunks::<2>().0.to_vec())
}

/// How loud a part is, never quite silent.
fn loudness(sound: &[[f32; 2]], from: f64, to: f64) -> f64 {
    let at = |seconds: f64, least: usize| ((seconds * RATE).max(0.0) as usize).max(least).min(sound.len());
    let part = sound.get(at(from, 0)..at(to, 1)).unwrap_or_default();
    let sum: f64 = part.iter().flatten().map(|s| f64::from(*s) * f64::from(*s)).sum();
    (sum / (part.len() * 2).max(1) as f64).sqrt().max(1e-4)
}

/// The song evenly under the voice.
pub(crate) fn even(file: &Path, song: &SongInVideo, duration: f64, stop: &Stop) -> Result<Stereo> {
    let sound = read(file, None, stop)?;
    let round = sound.len().saturating_sub(RATE as usize).max(1);
    let first = (song.first_beat * RATE) as usize;
    let gain = decibels(-23.0) / loudness(&sound, song.first_beat, song.duration.min(song.first_beat + duration));
    let line = [(0.0, 0.0), (1.0, 1.0), (duration - 2.5, 1.0), (duration - 0.1, 0.0)];
    let sample = |i: usize| {
        let gain = gain * along(&line, i as f64 / RATE);
        sound.get((first + i) % round).map_or([0.0; 2], |sample| sample.map(|s| f64::from(s) * gain))
    };
    Ok((0..(duration * RATE) as usize).map(sample).collect())
}

/// The song with its drop on the drop of the video. Under the voice it sounds as if from the next room.
pub(crate) fn with_drop(file: &Path, song: &SongInVideo, duration: f64, beats: &Beats, stop: &Stop) -> Result<Stereo> {
    let count = (duration * RATE) as usize;
    let Beats { drop_at: drop, peak_at, beat, hits, .. } = *beats;
    let clear = read(file, None, stop)?;
    let muffled = read(file, Some("lowpass=f=420,lowpass=f=420"), stop)?;
    let block = 16.0 * song.beat;
    let block_samples = (block * RATE).round_ties_even().max(1.0) as i64;
    let (drop_sample, song_drop) = ((drop * RATE) as usize, (song.drop_at * RATE) as i64);

    // where in the song second 0 falls. When the song drops sooner than the video, its start is repeated
    let mut start = song_drop - drop_sample as i64;
    while start < (song.first_beat * RATE) as i64 {
        start += block_samples;
    }
    let voice_samples = peak_at * RATE;
    let quiet = if start as f64 + voice_samples < song_drop as f64 {
        let from = start as f64 / RATE;
        loudness(&muffled, from, (from + 1.0).max((start as f64 + voice_samples) / RATE))
    } else {
        loudness(&muffled, (song.drop_at - block).max(0.0), song.drop_at)
    };
    let quiet = decibels(-20.0) / quiet;

    let mut music = vec![[0.0; 2]; count];
    let blend = (0.03 * RATE) as usize;
    let (mut at, mut from) = (0, start);
    while at < drop_sample {
        let length = (drop_sample - at).min(usize::try_from(song_drop - from).unwrap_or(0));
        let Some(part) = usize::try_from(from).ok().and_then(|from| muffled.get(from..)).filter(|_| length > 0) else {
            break;
        };
        let part = &part[..part.len().min(length + blend)];
        let mut gains = vec![1.0; part.len()];
        if at > 0 {
            gains.iter_mut().zip(ramp(0.0, 1.0, blend)).for_each(|(gain, fade)| *gain *= fade);
        }
        if length < drop_sample - at {
            gains.iter_mut().rev().zip(ramp(0.0, 1.0, blend)).for_each(|(gain, fade)| *gain *= fade);
        }
        for ((to, sample), gain) in music.iter_mut().skip(at).zip(part).zip(gains) {
            to[0] += f64::from(sample[0]) * gain;
            to[1] += f64::from(sample[1]) * gain;
        }
        at += length;
        if song_drop > block_samples {
            from = song_drop - block_samples;
        }
    }
    let after = usize::try_from(song_drop - (0.004 * RATE) as i64).unwrap_or(0);
    let mut after = clear.get(after..).unwrap_or_default().iter();
    for to in music.iter_mut().skip(drop_sample) {
        *to = after.next().map_or([0.0; 2], |sample| sample.map(f64::from));
    }

    let loud = decibels(-10.5) / loudness(&clear, song.drop_at, song.drop_at + 8.0 * beat);
    let end = drop + f64::from(hits) * beat;
    let line = [
        (0.0, 0.0),
        (0.7, quiet * 0.5),
        (peak_at * 0.4, quiet * 0.75),
        ((peak_at - 0.4).max(peak_at * 0.8), quiet * 1.5),
        (peak_at + 0.12, quiet * 0.05),
        (drop - 0.32, 0.0),
        (drop - 0.001, 0.0),
        (drop, loud),
        (end, loud),
        (end + 1.5, loud * 0.75),
        (duration - 0.1, 0.0),
    ];
    crate::signal::shape(&mut music, &line);
    Ok(music)
}
