//! Detects whether a clip's audio is mostly music rather than spoken voice, using pure-Rust DSP
//! features (no ML model, no external library). Used to warn in the Sound panel rather than spoil music
//! with speech high-pass and gating.

use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

use realfft::RealFftPlanner;

use crate::{Error, Result};

/// Maximum seconds scanned per clip; enough to distinguish speech from music in ~15 ms.
const MAX_SECONDS: usize = 30;
/// FFT window at the ~16 kHz analysis rate (64 ms at 16 kHz -> 15.625 Hz per bin).
const FFT_SIZE: usize = 1024;
/// Hop between spectral frames (32 ms at 16 kHz -> 31.25 Hz frame rate).
const HOP_SIZE: usize = 512;
/// Envelope FFT size for syllable-rate modulation (64 frames = 2.05 s at 31.25 Hz -> 0.488 Hz per bin).
const MOD_FRAMES: usize = 64;
/// Minimum active frames required (~1.5 s of non-silent audio) before calling a clip mostly music.
const MIN_ACTIVE_FRAMES: usize = 45;
/// Active frame level floor (dBFS); quieter frames are ignored when measuring spectral statistics.
const ACTIVE_FLOOR_DB: f64 = -55.0;
/// Floor for power-to-dB conversions (-120 dBFS).
const SILENCE_POWER: f64 = 1e-12;

/// Syllable-rate (2–8 Hz) modulation index below this indicates sustained audio rather than speech.
const MAX_SPEECH_MODULATION: f64 = 0.24;
/// Adjacent 64 ms log-band cosine similarity at or above this indicates steady musical harmony.
const MIN_SPECTRAL_PERSISTENCE: f64 = 0.980;
/// Spectral flatness below this rejects broadband noise (rain, traffic, pink/white hiss).
const MAX_SPECTRAL_FLATNESS: f64 = 0.18;
/// Narrowband harmonic peak energy share at or above this rejects non-tonal rumble/wind.
const MIN_TONAL_PEAK_SHARE: f64 = 0.17;
/// Minimum pause-frame tonal peak share for background music under speech.
const BG_MUSIC_MIN_TONAL: f64 = 0.12;
/// Minimum pause-frame persistence for harmonic background music under speech.
const BG_MUSIC_MIN_PERSISTENCE: f64 = 0.88;
/// Minimum pause low-bass drop (`raw_db - hp_db`) for bass-led background music (paired with tonal check).
const BG_MUSIC_MIN_BASS_DROP_DB: f64 = 3.5;
/// Minimum pause-frame tonal share for bass-led background music (rejects pure 60/180 Hz hum where tonal ≈ 0).
const BG_MUSIC_BASS_MIN_TONAL: f64 = 0.08;

/// Music classification for a clip: whether the whole clip is mostly music, and whether audible music
/// is present either throughout or in pauses under speech.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct MusicPresence {
    /// Whole clip is mostly music (used by the Sound panel warning).
    pub mostly_music: bool,
    /// Audible music is present in the clip (whole clip or background bed under speech).
    pub has_music: bool,
}

/// Returns `true` when `path` (16-bit PCM WAV) looks mostly like music rather than spoken voice.
/// Short or silent clips return `false`.
pub fn is_mostly_music(path: &Path) -> Result<bool> {
    Ok(analyze_music(path, None)?.mostly_music)
}

/// Detects both mostly-music clips and audible background music in pauses under speech.
pub(crate) fn music_presence(
    path: &Path,
    raw_noise_db: f64,
    raw_speech_db: f64,
    raw_minus_hp_pause: f64,
) -> Result<MusicPresence> {
    analyze_music(path, Some((raw_noise_db, raw_speech_db, raw_minus_hp_pause)))
}

fn analyze_music(path: &Path, bg_hint: Option<(f64, f64, f64)>) -> Result<MusicPresence> {
    let (sample_rate, mono) = read_decimated_mono(path)?;
    if sample_rate == 0 || mono.len() < FFT_SIZE * 2 {
        return Ok(MusicPresence::default());
    }

    let mut planner = RealFftPlanner::<f64>::new();
    let fft = planner.plan_fft_forward(FFT_SIZE);
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut scratch = fft.make_scratch_vec();

    let hann: Vec<f64> = (0..FFT_SIZE)
        .map(|i| 0.5 * (1.0 - (2.0 * std::f64::consts::PI * i as f64 / (FFT_SIZE - 1) as f64).cos()))
        .collect();

    let mut voice_env = Vec::new();
    let mut flatness_vals = Vec::new();
    let mut tonal_vals = Vec::new();
    let mut persistence_vals = Vec::new();
    let mut prev_bands: Option<[f64; 24]> = None;

    // Per-frame arrays for pause-frame background-music detection (same 15.625 Hz/bin grid).
    let mut frame_db = Vec::new();
    let mut frame_hp_db = Vec::new();
    let mut frame_flat = Vec::new();
    let mut frame_tonal = Vec::new();
    let mut frame_bands = Vec::new();

    let mut start = 0;
    while start + FFT_SIZE <= mono.len() {
        let mut power = 0.0;
        for (dst, (&sample, &win)) in input.iter_mut().zip(mono[start..start + FFT_SIZE].iter().zip(&hann)) {
            let v = sample * win;
            *dst = v;
            power += v * v;
        }
        let db = 10.0 * (power / FFT_SIZE as f64).max(SILENCE_POWER).log10();
        let _ = fft.process_with_scratch(&mut input, &mut spectrum, &mut scratch);

        let mag2: Vec<f64> = spectrum.iter().map(|c| c.re * c.re + c.im * c.im).collect();
        // 250..3200 Hz voice band (bins 16..205 at 15.625 Hz/bin).
        let e_voice: f64 = mag2[16..205].iter().sum();
        voice_env.push((e_voice + SILENCE_POWER).sqrt());

        // Spectral flatness on 156..4000 Hz (bins 10..256).
        let sub = &mag2[10..256];
        let mean = sub.iter().sum::<f64>() / sub.len() as f64;
        let log_mean = sub.iter().map(|&v| v.max(SILENCE_POWER).ln()).sum::<f64>() / sub.len() as f64;
        let flat = log_mean.exp() / mean.max(SILENCE_POWER);

        // Narrowband tonal peak share: fraction of energy in bins > 5x the median of +-4 neighbors.
        let e_tot = sub.iter().sum::<f64>() + SILENCE_POWER;
        let mut e_peak = 0.0;
        let mut nb = [0.0_f64; 8];
        for k in 14..252 {
            nb[..4].copy_from_slice(&mag2[k - 4..k]);
            nb[4..].copy_from_slice(&mag2[k + 1..k + 5]);
            nb.sort_by(f64::total_cmp);
            if mag2[k] > 5.0 * nb[4] {
                e_peak += mag2[k];
            }
        }
        let tonal = e_peak / e_tot;

        // 24 coarse log-energy bands across bins 6..246 for frame-to-frame spectral persistence.
        let mut bands = [0.0_f64; 24];
        let mut norm2 = 0.0;
        for (b, slot) in bands.iter_mut().enumerate() {
            let sum: f64 = mag2[6 + b * 10..6 + (b + 1) * 10].iter().sum();
            let val = sum.ln_1p();
            *slot = val;
            norm2 += val * val;
        }
        let norm = norm2.sqrt() + SILENCE_POWER;
        for slot in &mut bands {
            *slot /= norm;
        }

        if bg_hint.is_some() {
            // 110..4000 Hz energy (bins 7..256) to rank pause vs speech frames without sub-bass bias.
            let e_hp: f64 = mag2[7..256].iter().sum::<f64>() / FFT_SIZE as f64;
            frame_db.push(db);
            frame_hp_db.push(10.0 * e_hp.max(SILENCE_POWER).log10());
            frame_flat.push(flat);
            frame_tonal.push(tonal);
            frame_bands.push(bands);
        }

        if db > ACTIVE_FLOOR_DB {
            flatness_vals.push(flat);
            tonal_vals.push(tonal);
            if let Some(prev) = prev_bands {
                let cos: f64 = prev.iter().zip(&bands).map(|(a, b)| a * b).sum();
                persistence_vals.push(cos);
            }
            prev_bands = Some(bands);
        } else {
            prev_bands = None;
        }
        start += HOP_SIZE;
    }

    let mut mostly_music = false;
    if flatness_vals.len() >= MIN_ACTIVE_FRAMES && !persistence_vals.is_empty() {
        // Syllable-rate modulation (2..8 Hz) over 64-frame (2.05 s) overlapping chunks.
        let mod_fft = planner.plan_fft_forward(MOD_FRAMES);
        let mut mod_in = mod_fft.make_input_vec();
        let mut mod_out = mod_fft.make_output_vec();
        let mut mod_scratch = mod_fft.make_scratch_vec();
        let mut mod_vals = Vec::new();
        let mut at = 0;
        while at + MOD_FRAMES <= voice_env.len() {
            let seg = &voice_env[at..at + MOD_FRAMES];
            let mean = seg.iter().sum::<f64>() / MOD_FRAMES as f64;
            if mean >= 1e-4 {
                for (dst, &x) in mod_in.iter_mut().zip(seg) {
                    *dst = (x - mean) / mean;
                }
                let _ = mod_fft.process_with_scratch(&mut mod_in, &mut mod_out, &mut mod_scratch);
                // 0.488 Hz per bin -> bins 4..17 cover 1.95..8.3 Hz (syllable rate).
                let energy: f64 = mod_out[4..17].iter().map(|c| c.re * c.re + c.im * c.im).sum();
                mod_vals.push(energy.sqrt() / MOD_FRAMES as f64);
            }
            at += MOD_FRAMES / 2;
        }
        if !mod_vals.is_empty() {
            let mod4 = median(&mut mod_vals);
            let pers = median(&mut persistence_vals);
            let flat = median(&mut flatness_vals);
            let tonal = median(&mut tonal_vals);
            mostly_music = mod4 < MAX_SPEECH_MODULATION
                && pers >= MIN_SPECTRAL_PERSISTENCE
                && flat < MAX_SPECTRAL_FLATNESS
                && tonal >= MIN_TONAL_PEAK_SHARE;
        }
    }

    let mut bg_music = false;
    if let Some((raw_noise_db, raw_speech_db, raw_minus_hp_pause)) = bg_hint {
        let raw_snr = raw_speech_db - raw_noise_db;
        let pause_audible = raw_noise_db > -60.0 && raw_snr < 28.0;
        if pause_audible && frame_hp_db.len() >= 16 {
            let mut sorted_hp = frame_hp_db.clone();
            sorted_hp.sort_by(f64::total_cmp);
            let thr_p = sorted_hp[sorted_hp.len() * 25 / 100];
            let pidx: Vec<usize> =
                (0..frame_hp_db.len()).filter(|&i| frame_hp_db[i] <= thr_p && frame_db[i] > -80.0).collect();
            if pidx.len() >= 5 {
                let mut p_ton_vals: Vec<f64> = pidx.iter().map(|&i| frame_tonal[i]).collect();
                let mut p_flt_vals: Vec<f64> = pidx.iter().map(|&i| frame_flat[i]).collect();
                let mut p_prs_vals: Vec<f64> = pidx
                    .windows(2)
                    .filter(|w| w[1] == w[0] + 1)
                    .map(|w| frame_bands[w[0]].iter().zip(&frame_bands[w[1]]).map(|(a, b)| a * b).sum())
                    .collect();
                let p_ton = median(&mut p_ton_vals);
                let p_flt = median(&mut p_flt_vals);
                let p_prs = if p_prs_vals.is_empty() { 0.0 } else { median(&mut p_prs_vals) };
                bg_music = p_flt < MAX_SPECTRAL_FLATNESS
                    && ((p_ton >= BG_MUSIC_MIN_TONAL && p_prs >= BG_MUSIC_MIN_PERSISTENCE)
                        || (raw_minus_hp_pause >= BG_MUSIC_MIN_BASS_DROP_DB && p_ton >= BG_MUSIC_BASS_MIN_TONAL));
            }
        }
    }

    Ok(MusicPresence { mostly_music, has_music: mostly_music || bg_music })
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// Reads up to [`MAX_SECONDS`] of a 16-bit PCM WAV file and decimates it to ~16 kHz mono via boxcar averaging.
fn read_decimated_mono(path: &Path) -> Result<(u32, Vec<f64>)> {
    let bad = || Error::bad_file(path, "not a 16-bit PCM wav file");
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut start = [0; 12];
    file.read_exact(&mut start).map_err(|_| bad())?;
    if &start[..4] != b"RIFF" || &start[8..] != b"WAVE" {
        return Err(bad());
    }
    let (mut at, mut channels, mut rate) = (12_u64, 0_u16, 0_u32);
    let (data_start, data_bytes) = loop {
        let mut head = [0; 8];
        file.seek(SeekFrom::Start(at))?;
        file.read_exact(&mut head).map_err(|_| bad())?;
        let length = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        match &head[..4] {
            b"fmt " => {
                let mut fmt = [0; 16];
                file.read_exact(&mut fmt).map_err(|_| bad())?;
                channels = u16::from_le_bytes([fmt[2], fmt[3]]);
                rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
                let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
                if channels == 0 || channels > 2 || rate == 0 || bits != 16 {
                    return Err(bad());
                }
            }
            b"data" => {
                if channels == 0 || rate == 0 {
                    return Err(bad());
                }
                break (at + 8, length.min(size.saturating_sub(at + 8)));
            }
            _ => {}
        }
        at += 8 + length + length % 2;
    };

    let frame_bytes = usize::from(channels) * 2;
    let max_bytes = (u64::from(rate) * MAX_SECONDS as u64 * frame_bytes as u64).min(data_bytes);
    let decimate = (rate / 16_000).max(1) as usize;
    let out_rate = rate / decimate as u32;

    file.seek(SeekFrom::Start(data_start))?;
    let mut reader = BufReader::new(file.take(max_bytes));
    let mut buf = vec![0_u8; 4096 * frame_bytes];
    let mut out = Vec::with_capacity((max_bytes as usize / frame_bytes) / decimate + 1);
    let (mut acc, mut count) = (0.0_f64, 0_usize);
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            let n = reader.read(&mut buf[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        let usable = (filled / frame_bytes) * frame_bytes;
        if usable == 0 {
            break;
        }
        if channels == 2 {
            for frame in buf[..usable].as_chunks::<4>().0 {
                let l = f64::from(i16::from_le_bytes([frame[0], frame[1]]));
                let r = f64::from(i16::from_le_bytes([frame[2], frame[3]]));
                acc += (l + r) / 65536.0;
                count += 1;
                if count == decimate {
                    out.push(acc / decimate as f64);
                    (acc, count) = (0.0, 0);
                }
            }
        } else {
            for frame in buf[..usable].as_chunks::<2>().0 {
                acc += f64::from(i16::from_le_bytes(*frame)) / 32768.0;
                count += 1;
                if count == decimate {
                    out.push(acc / decimate as f64);
                    (acc, count) = (0.0, 0);
                }
            }
        }
        if filled < buf.len() {
            break;
        }
    }
    Ok((out_rate, out))
}

#[cfg(test)]
mod tests {
    use takeworks_programs::{Run, Stop, arguments};

    use super::*;

    #[test]
    fn distinguishes_music_from_speech_noise_and_silence() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let make = |name: &str, expr: &str| {
            let path = home.path().join(name);
            Run::ffmpeg(arguments!["-f", "lavfi", "-i", expr, "-ac", "2", "-c:a", "pcm_s16le", &path])
                .wait(&stop)
                .unwrap();
            path
        };

        // Sustained harmonic music chord + gentle pulse -> mostly music
        let music = make(
            "music.wav",
            "aevalsrc='0.12*(sin(2*PI*261.6*t)+sin(2*PI*329.6*t)+sin(2*PI*392*t)+0.5*sin(2*PI*523.2*t))*(0.75+0.25*sin(2*PI*0.6*t))':s=48000:d=8",
        );
        assert!(is_mostly_music(&music).unwrap(), "sustained chords should be detected as mostly music");

        // Speech-like 4 Hz syllable modulation with shifting formants and pauses -> not music
        let speech = make(
            "speech.wav",
            "aevalsrc='0.22*(sin(2*PI*(180+60*sin(2*PI*3.5*t))*t)+0.6*sin(2*PI*(700+300*sin(2*PI*4.5*t))*t))*max(0,sin(2*PI*2.2*t))*between(mod(t,2.5),0.2,2.0)':s=48000:d=8",
        );
        assert!(!is_mostly_music(&speech).unwrap(), "syllable-modulated speech should not be flagged as music");

        // Broadband pink noise -> not music
        let noise = make("noise.wav", "anoisesrc=a=0.08:c=pink:r=48000:d=8");
        assert!(!is_mostly_music(&noise).unwrap(), "pink noise should not be flagged as music");

        // Silence -> not music
        let silence = make("silence.wav", "aevalsrc='0':s=48000:d=4");
        assert!(!is_mostly_music(&silence).unwrap(), "silence should not be flagged as music");
    }
}
