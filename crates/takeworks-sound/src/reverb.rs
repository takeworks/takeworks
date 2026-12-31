//! A big room around the voice. It fades in about 2.3 seconds and comes 38 ms late, so words stay clear.

use realfft::RealFftPlanner;

use crate::{
    RATE,
    random::Random,
    signal::{Stereo, in_room, seconds},
};

const LENGTH: f64 = 2.6;
const FADE: f64 = 2.3;
const DELAY: f64 = 0.038;

/// The room alone, as loud as the voice sent into it.
pub(crate) fn reverb(voice: &[f64]) -> Stereo {
    let mut random = Random::new(7);
    let mut room: Stereo = random.normal_pairs(seconds(LENGTH).count());
    for (sample, t) in room.iter_mut().zip(seconds(LENGTH)) {
        let gain = (-t * 6.9 / FADE).exp() * (1.0 - (-t * 90.0).exp());
        *sample = sample.map(|s| s * gain);
    }
    for side in 0..2 {
        soften(&mut room, side);
    }
    let late = vec![[0.0; 2]; (DELAY * RATE) as usize];
    let room: Stereo = late.into_iter().chain(room).collect();
    in_room(&voice.iter().map(|sample| [*sample; 2]).collect(), &room)
}

/// Takes away the highest and lowest tones of one side, and sets its strength to 1.
fn soften(room: &mut Stereo, side: usize) {
    let count = room.len();
    let mut planner = RealFftPlanner::<f64>::new();
    let (forward, backward) = (planner.plan_fft_forward(count), planner.plan_fft_inverse(count));
    let mut samples: Vec<f64> = room.iter().map(|sample| sample[side]).collect();
    let mut spectrum = forward.make_output_vec();
    // the sizes come from the planner itself
    let _ = forward.process(&mut samples, &mut spectrum);
    for (i, value) in spectrum.iter_mut().enumerate() {
        let frequency = i as f64 * RATE / count as f64;
        let square = frequency * frequency;
        *value *= 1.0 / (1.0 + (frequency / 3600.0).powi(2)) * (square / (square + 220.0 * 220.0));
    }
    let _ = backward.process(&mut spectrum, &mut samples);
    let strength = samples.iter().map(|s| s * s).sum::<f64>().sqrt().max(1e-12);
    room.iter_mut().zip(samples).for_each(|(to, sample)| to[side] = sample / strength);
}
