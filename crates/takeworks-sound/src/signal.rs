//! Small tools for lists of samples.

use std::f64::consts::TAU;

use realfft::RealFftPlanner;

/// Left and right.
pub(crate) type Stereo = Vec<[f64; 2]>;

/// The pitch of a note, where 69 is the A of 440 Hz.
pub(crate) fn pitch(note: i32) -> f64 {
    440.0 * 2_f64.powf(f64::from(note - 69) / 12.0)
}

/// Seconds since the start, for `length` seconds.
pub(crate) fn seconds(length: f64) -> impl Iterator<Item = f64> + Clone {
    (0..(length * crate::RATE) as usize).map(|i| i as f64 / crate::RATE)
}

/// A sine wave.
pub(crate) fn sine(frequency: f64, time: f64) -> f64 {
    (TAU * frequency * time).sin()
}

/// Rises from 0 to 1 with a soft start and end.
pub(crate) fn ease(x: f64) -> f64 {
    x * x * (3.0 - 2.0 * x)
}

/// `count` numbers from `from` to `to`, both included.
pub(crate) fn ramp(from: f64, to: f64, count: usize) -> impl Iterator<Item = f64> {
    let step = (to - from) / count.saturating_sub(1).max(1) as f64;
    (0..count).map(move |i| if i > 0 && i + 1 == count { to } else { from + i as f64 * step })
}

/// The height at `x` of a line through points sorted from left to right. It is level outside them.
pub(crate) fn along(points: &[(f64, f64)], x: f64) -> f64 {
    let after = points.partition_point(|(at, _)| *at <= x);
    match (after.checked_sub(1).map(|i| points[i]), points.get(after)) {
        (Some((x0, y0)), Some((x1, y1))) => (y1 - y0) / (x1 - x0) * (x - x0) + y0,
        (Some((_, y)), None) | (None, Some(&(_, y))) => y,
        (None, None) => 0.0,
    }
}

/// How loud, as the square root of the average square.
pub(crate) fn loudness(sound: &[[f64; 2]]) -> f64 {
    (sound.iter().flatten().map(|s| s * s).sum::<f64>() / (sound.len() * 2) as f64).sqrt()
}

pub(crate) fn peak(sound: &[[f64; 2]]) -> f64 {
    sound.iter().flatten().fold(0.0, |peak, sample| sample.abs().max(peak))
}

/// The average around every sample, over `width` samples. The ends count as silence.
pub(crate) fn blurred(sound: &[f64], width: usize) -> Vec<f64> {
    let mut sums = Vec::with_capacity(sound.len() + 1);
    sums.push(0.0);
    let mut sum = 0.0;
    for sample in sound {
        sum += sample;
        sums.push(sum);
    }
    let ahead = (width - 1) / 2;
    let end = |i: usize| sums[(i + ahead + 1).min(sound.len())];
    let start = |i: usize| sums[(i + ahead + 1).saturating_sub(width).min(sound.len())];
    (0..sound.len()).map(|i| (end(i) - start(i)) / width as f64).collect()
}

/// The change from each sample to the next, starting from 0.
pub(crate) fn changes(sound: &[f64]) -> Vec<f64> {
    std::iter::once(0.0).chain(sound.iter().copied()).zip(sound).map(|(before, now)| now - before).collect()
}

/// Fades from `room` added to every sample: how `sound` is heard in that room. As long as `sound`.
pub(crate) fn in_room(sound: &Stereo, room: &Stereo) -> Stereo {
    let size = (sound.len() + room.len()).next_power_of_two();
    let mut planner = RealFftPlanner::<f64>::new();
    let (forward, backward) = (planner.plan_fft_forward(size), planner.plan_fft_inverse(size));
    let spectrum = |samples: &Stereo, side: usize| {
        let mut padded = forward.make_input_vec();
        padded.iter_mut().zip(samples).for_each(|(to, from)| *to = from[side]);
        let mut out = forward.make_output_vec();
        // the sizes come from the planner itself
        let _ = forward.process(&mut padded, &mut out);
        out
    };
    let mut heard = vec![[0.0; 2]; sound.len()];
    for side in 0..2 {
        let mut product = spectrum(sound, side);
        product.iter_mut().zip(spectrum(room, side)).for_each(|(a, b)| *a *= b);
        let mut out = backward.make_output_vec();
        let _ = backward.process(&mut product, &mut out);
        heard.iter_mut().zip(out).for_each(|(to, sample)| to[side] = sample / size as f64);
    }
    heard
}

/// Adds a sound at a moment. `right` is how far to the right it is, from 0 to 1.
pub(crate) fn add(to: &mut Stereo, at: f64, sound: &[f64], gain: f64, right: f64) {
    let start = (at * crate::RATE) as i64;
    let Some(rest) = usize::try_from(start).ok().and_then(|start| to.get_mut(start..)) else { return };
    let sides = [2.0 * (1.0 - right), 2.0 * right];
    for (to, sample) in rest.iter_mut().zip(sound) {
        to[0] += sample * gain * sides[0];
        to[1] += sample * gain * sides[1];
    }
}

/// Multiplies every moment by the height of a line at that second.
pub(crate) fn shape(sound: &mut Stereo, line: &[(f64, f64)]) {
    for (i, sample) in sound.iter_mut().enumerate() {
        let gain = along(line, i as f64 / crate::RATE);
        *sample = sample.map(|s| s * gain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_level_outside_its_points() {
        let line = [(1.0, 10.0), (2.0, 20.0), (2.0, 40.0)];
        assert_eq!([0.0, 1.0, 1.5, 2.0, 9.0].map(|x| along(&line, x)), [10.0, 10.0, 15.0, 40.0, 40.0]);
        assert_eq!(along(&[], 1.0), 0.0);
    }

    #[test]
    fn blurring_centres_like_numpy() {
        // np.convolve([1, 2, 3, 4, 5], np.ones(w) / w, "same")
        let near = |a: Vec<f64>, b: [f64; 5]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-12);
        let sound = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert!(near(blurred(&sound, 4), [0.75, 1.5, 2.5, 3.5, 3.0]));
        assert!(near(blurred(&sound, 3), [1.0, 2.0, 3.0, 4.0, 3.0]));
    }

    #[test]
    fn a_room_with_one_echo() {
        let heard = in_room(&vec![[1.0, 2.0], [0.0, 0.0], [0.0, 0.0]], &vec![[1.0, 1.0], [0.5, 0.0]]);
        let expected = [[1.0, 2.0], [0.5, 0.0], [0.0, 0.0]];
        assert!(heard.iter().flatten().zip(expected.iter().flatten()).all(|(a, b)| (a - b).abs() < 1e-12));
    }
}
