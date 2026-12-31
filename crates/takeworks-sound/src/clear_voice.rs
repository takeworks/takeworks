//! Makes spoken voice clearer using only built-in ffmpeg filters: measures each clip first so steady
//! noise, clean speech, distant second speakers, moving wind/traffic, and background music each receive
//! calibrated processing with zero time shift against the picture and never make a clip worse.

use std::{
    fs::{self, File},
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

use takeworks_programs::{Run, Stop, arguments};

use crate::{Error, Result, mostly_music::music_presence};

/// Delay of ffmpeg's `afftdn` overlap-add window at 48 kHz (25 ms = 1200 samples), measured with sharp step onsets.
const AFFTDN_DELAY_SAMPLES: u64 = 1200;
/// Samples of one channel in a 50 ms measurement window at 48 kHz.
const WINDOW_SAMPLES: usize = 2400;
/// Floor for log10 RMS calculations, equal to -120 dBFS.
const SILENCE_POWER: f64 = 1e-12;
/// Floor for peak amplitude log calculations, equal to -120 dBFS.
const SILENCE_PEAK: f64 = 1e-6;
/// Below this active speech level (dBFS), a clip has no speech to boost.
const SPEECH_FLOOR_DB: f64 = -50.0;
/// Below this signal-to-noise gap (dB), clean-path pre-gain stays at 0 dB so pure noise is not amplified.
const MIN_SNR_DB: f64 = 6.0;
/// True-peak ceiling of the zero-latency limiter (linear, about -1.4 dBFS) to avoid intersample clipping.
const LIMITER_CEILING: &str = "0.85";

/// How strongly a voice is cleaned and leveled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Strength {
    /// Gentle cleanup and leveling.
    Light,
    /// Balanced cleanup and leveling for typical recordings.
    Normal,
    /// Stronger noise reduction and leveling for noisy rooms or loud music.
    Strong,
}

impl Strength {
    /// Short name for filenames and diagnostics.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Normal => "normal",
            Self::Strong => "strong",
        }
    }
}

/// Measured acoustic profile of a 16-bit PCM WAV file across 50 ms windows.
#[derive(Debug, Clone, Copy)]
struct Profile {
    /// Total samples per channel.
    samples: u64,
    /// 10th-percentile full-band 50 ms RMS (dBFS).
    raw_noise_db: f64,
    /// 25th-percentile full-band 50 ms RMS (dBFS), capturing gusts/swells in pauses.
    raw_p25: f64,
    /// 70th-percentile full-band 50 ms RMS (dBFS), representing typical active speech (not just loudest peaks).
    raw_p70: f64,
    /// 90th-percentile full-band 50 ms RMS (dBFS).
    raw_speech_db: f64,
    /// 10th-percentile ~100 Hz high-passed 50 ms RMS (dBFS).
    hp_noise_db: f64,
    /// 25th-percentile ~100 Hz high-passed 50 ms RMS (dBFS).
    hp_p25: f64,
    /// 70th-percentile ~100 Hz high-passed 50 ms RMS (dBFS), representing typical active speech.
    hp_p70: f64,
    /// 90th-percentile ~100 Hz high-passed 50 ms RMS (dBFS).
    hp_speech_db: f64,
    /// 5th-percentile high-passed 50 ms RMS (dBFS).
    hp_p05: f64,
    /// 30th-percentile high-passed 50 ms RMS (dBFS).
    hp_p30: f64,
    /// 95th-percentile 50 ms peak amplitude (dBFS), used to preserve limiter headroom on safe paths.
    peak_p95: f64,
    /// 90th-to-10th percentile drift of 2-second noise floors (dB), capturing moving noise or room shifts.
    floor_drift: f64,
    /// 90th-to-15th percentile spread of active frames (`> hp_noise_db + 8 dB`), capturing close+far speakers.
    active_spread: f64,
    /// Median `raw_db - hp_db` across the quietest 30% of frames, capturing sub-100 Hz bass in pauses.
    raw_minus_hp_pause: f64,
}

impl Profile {
    fn raw_snr(self) -> f64 {
        self.raw_speech_db - self.raw_noise_db
    }

    fn raw_snr_p25(self) -> f64 {
        self.raw_speech_db - self.raw_p25
    }

    fn hp_snr(self) -> f64 {
        self.hp_speech_db - self.hp_noise_db
    }

    fn hp_snr_p25(self) -> f64 {
        self.hp_speech_db - self.hp_p25
    }

    fn pause_spread(self) -> f64 {
        self.hp_p30 - self.hp_p05
    }

    /// True when pauses contain audible moving/gusty noise rather than a steady floor.
    fn has_moving_noise(self) -> bool {
        let noisy_pauses = self.raw_snr() < 24.0 || self.raw_snr_p25() < 21.0;
        noisy_pauses && (self.pause_spread() > 4.5 || self.floor_drift > 6.0)
    }
}

/// True when the clip is too noisy (before or after Stage 1) or has moving noise, so dual gates and heavy
/// two-stage compressor make-up would either pump (> 15 dB swing) or lift pauses more than speech.
fn is_uncleanable(orig: Profile, post: Profile) -> bool {
    post.hp_snr() < 27.0
        || post.hp_snr_p25() < 22.0
        || orig.hp_snr() < 22.0
        || orig.hp_snr_p25() < 20.0
        || orig.has_moving_noise()
}

/// Cleans and levels speech from `source` (48 kHz stereo 16-bit WAV) into `target` atomically, preserving exact
/// sample length and timing (zero time shift). Never modifies `source`.
pub fn clear_voice(source: &Path, target: &Path, strength: Strength, stop: &Stop) -> Result<()> {
    let orig = measure_wav(source)?;
    let music = music_presence(source, orig.raw_noise_db, orig.raw_speech_db, orig.raw_minus_hp_pause)?;
    // a program that outlived a killed app may still be writing its own draft
    let pid = std::process::id();
    let draft = target.with_extension(format!("{pid}.part.wav"));

    if music.has_music {
        // Music-safe single pass: preserves <100 Hz bass, avoids afftdn hollowing and gate pumping,
        // keeps speech-vs-pause SNR intact and gain swing well under 15 dB.
        let filter = music_safe_filter(strength, orig, music.mostly_music);
        run_ffmpeg(source, &draft, &filter, stop)?;
        return Ok(fs::rename(draft, target)?);
    }

    // Speech-denoise path: run Stage 1 (highpass + steady afftdn with exact delay compensation),
    // measure how much the pauses actually cleaned up, then choose Stage 2 dynamics from what was found.
    let stage1 = target.with_extension(format!("{pid}.s1.part.wav"));
    let s1_filter = denoise_stage1_filter(strength, orig);
    run_ffmpeg(source, &stage1, &s1_filter, stop)?;

    let post = match measure_wav(&stage1) {
        Ok(p) => p,
        Err(e) => {
            let _ = fs::remove_file(&stage1);
            return Err(e);
        }
    };
    let post_snr = post.hp_snr();
    let gain_p10 = post_snr - orig.raw_snr();
    let gain_p25 = post.hp_snr_p25() - orig.raw_snr_p25();
    let gain_mid = (post.hp_p70 - post.hp_p25) - (orig.raw_p70 - orig.raw_p25);
    let uncleanable = is_uncleanable(orig, post);

    // If pauses are uncleanable and Stage 1 (highpass + afftdn) either did not clearly improve pauses
    // across p10, p25, and p70-p25, or swung pauses too deeply (> 12.5 dB), discard Stage 1 and
    // apply clean uniform leveling directly to `source` so SNR never drops and gain swing stays <= 15 dB.
    let too_much_swing = gain_p10 > 12.5;
    if uncleanable && (gain_p10.min(gain_p25).min(gain_mid) < 0.8 || too_much_swing) {
        let _ = fs::remove_file(&stage1);
        let filter = safe_level_filter(strength, orig);
        run_ffmpeg(source, &draft, &filter, stop)?;
        return Ok(fs::rename(draft, target)?);
    }

    let s2_filter = dynamics_stage2_filter(strength, orig, post);
    let ran = run_ffmpeg(&stage1, &draft, &s2_filter, stop);
    let _ = fs::remove_file(&stage1);
    ran?;
    Ok(fs::rename(draft, target)?)
}

fn run_ffmpeg(source: &Path, draft: &Path, filter: &str, stop: &Stop) -> Result<()> {
    let words = arguments!["-i", source, "-af", filter, "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le", draft];
    let ran = Run::ffmpeg(words).patience(Duration::from_secs(600)).wait(stop);
    if let Err(e) = ran {
        let _ = fs::remove_file(draft);
        return Err(e.into());
    }
    Ok(())
}

/// Music-safe filter chain: subsonic DC filter only (keeps `<100 Hz` bass), uniform peak-safe gain,
/// gentle vocal presence EQ, RMS peak-only compression strictly above typical speech, and zero-latency limiter.
fn music_safe_filter(strength: Strength, orig: Profile, mostly_music: bool) -> String {
    let (target, max_gain, eq, ratio) = match strength {
        Strength::Light => (-18.0, 10.0, "equalizer=f=2400:t=q:w=1.0:g=1.2", 1.3),
        Strength::Normal => (-17.0, 12.0, "equalizer=f=2400:t=q:w=1.0:g=1.8", 1.5),
        Strength::Strong => (-16.0, 14.0, "equalizer=f=2400:t=q:w=1.0:g=2.4", 1.7),
    };
    let pre_gain = if orig.raw_speech_db < SPEECH_FLOOR_DB {
        0.0
    } else if mostly_music {
        (target - orig.raw_speech_db).clamp(-6.0, 4.0)
    } else {
        let headroom = -2.5 - orig.peak_p95;
        (target - orig.raw_speech_db).min(headroom).clamp(-6.0, max_gain)
    };
    // Threshold sits above peak_p95 / p90+6 dB so median speech gets 0.0 dB gain reduction while loud spikes are tamed.
    let comp_thresh = (orig.raw_speech_db + pre_gain + 6.0).max(orig.peak_p95 + pre_gain - 1.0).clamp(-16.0, -3.0);
    format!(
        "highpass=f=22:p=2,\
         volume={pre_gain:.2}dB,\
         {eq},\
         acompressor=detection=rms:threshold={comp_thresh:.1}dB:ratio={ratio:.1}:attack=20:release=250:knee=1.2:makeup=0dB,\
         alimiter=limit={LIMITER_CEILING}:attack=5:release=60:level=disabled:latency=1"
    )
}

/// Clean fallback when pauses cannot be denoised at all (e.g. loud mid-band wind gusts): uniform peak-safe
/// leveling with subsonic DC filter and peak-only RMS compression strictly above speech, guaranteeing 0 dB SNR loss.
fn safe_level_filter(strength: Strength, orig: Profile) -> String {
    let (target, max_gain) = match strength {
        Strength::Light => (-17.0, 12.0),
        Strength::Normal => (-16.0, 14.0),
        Strength::Strong => (-15.5, 16.0),
    };
    let pre_gain = if orig.raw_speech_db < SPEECH_FLOOR_DB {
        0.0
    } else {
        let headroom = -3.0 - orig.peak_p95;
        let mut g = (target - orig.raw_speech_db).min(headroom).clamp(-6.0, max_gain);
        if orig.raw_noise_db + g > -24.0 {
            g = g.min(-24.0 - orig.raw_noise_db).max(-6.0);
        }
        g
    };
    let comp_thresh = (orig.raw_speech_db + pre_gain + 6.0).max(orig.peak_p95 + pre_gain - 1.0).clamp(-16.0, -3.0);
    format!(
        "highpass=f=22:p=2,\
         volume={pre_gain:.2}dB,\
         acompressor=detection=rms:threshold={comp_thresh:.1}dB:ratio=1.3:attack=25:release=260:knee=1.2:makeup=0dB,\
         alimiter=limit={LIMITER_CEILING}:attack=5:release=60:level=disabled:latency=1"
    )
}

/// Stage 1 of the speech path: 2-pole high-pass + steady-noise `afftdn` + exact 1200-sample delay compensation.
fn denoise_stage1_filter(strength: Strength, orig: Profile) -> String {
    let noisy = orig.hp_snr() < 22.0 || orig.hp_snr_p25() < 20.0 || orig.has_moving_noise();
    let (hp, nr, nf_off) = if noisy {
        match strength {
            Strength::Light => (80, 8, 6.0),
            Strength::Normal => (90, 10, 7.5),
            Strength::Strong => (100, 11, 8.5),
        }
    } else {
        match strength {
            Strength::Light => (80, 14, 10.0),
            Strength::Normal => (90, 22, 12.0),
            Strength::Strong => (100, 28, 14.0),
        }
    };
    // Keep noise-floor cap 4 dB below speech so low-SNR wind/traffic still gets real steady-floor denoising.
    let nf = (orig.hp_noise_db + nf_off).min(orig.hp_speech_db - 4.0).clamp(-78.0, -20.0);
    let end = orig.samples + AFFTDN_DELAY_SAMPLES;
    format!(
        "highpass=f={hp}:p=2,\
         afftdn=nr={nr}:nf={nf:.1}:tn=1,\
         apad=pad_len={AFFTDN_DELAY_SAMPLES},atrim=start_sample={AFFTDN_DELAY_SAMPLES}:end_sample={end},asetpts=PTS-STARTPTS"
    )
}

/// Stage 2 of the speech path, calibrated from actual post-denoise levels (`post`) vs original (`orig`):
/// - Uncleanable or moving noise (wind, traffic, heavy hiss): NO gate, uniform peak/pause-safe gain,
///   high-hiss rolloff, and RMS compression strictly bounded by the conservative SNR gained in Stage 1
///   (minimum of p10 and p25 pause improvement so gusts never fool the budget) so pauses never rise more
///   than speech and gain swing stays well below 15 dB.
/// - Clean two-speaker / wide dynamic range: NO gate so no far-speaker word falls further behind the close
///   speaker, paired with two-stage broadcast compression to bring the far speaker up.
/// - Clean / steady-noise single speaker: soft-start calibrated gates (`Light` gentlest, `Normal` = soft
///   normal, `Strong` fast 2.5 ms attack keeping first 40 ms of phrases within 3 dB) + presence EQ +
///   two-stage broadcast compression.
fn dynamics_stage2_filter(strength: Strength, orig: Profile, post: Profile) -> String {
    let (hp, target, max_gain) = match strength {
        Strength::Light => (80, -17.0, 15.0),
        Strength::Normal => (90, -16.0, 18.0),
        Strength::Strong => (100, -15.5, 20.0),
    };
    let post_snr = post.hp_snr();
    // Require both quiet pauses (p10) and louder pause gusts (p25) to improve before spending compression budget.
    let gain_p10 = post_snr - orig.raw_snr();
    let gain_p25 = post.hp_snr_p25() - orig.raw_snr_p25();
    let snr_gained = gain_p10.min(gain_p25).max(0.0);
    let uncleanable = is_uncleanable(orig, post);

    if uncleanable {
        let pre_gain = if post.hp_speech_db < SPEECH_FLOOR_DB {
            0.0
        } else {
            let headroom = -3.0 - post.peak_p95;
            let mut g = (target - post.hp_speech_db).min(headroom).clamp(-6.0, max_gain);
            if post.hp_noise_db + g > -24.0 {
                g = g.min(-24.0 - post.hp_noise_db).max(-6.0);
            }
            g
        };
        let max_budget = match strength {
            Strength::Light => 1.5,
            Strength::Normal => 2.5,
            Strength::Strong => 3.5,
        };
        // On moving noise (passing cars, wind gusts), p10/p25 track quiet troughs rather than peak swells,
        // so keep compression strictly peak-only above active speech (budget = 0) to guarantee SNR never drops.
        let budget = if orig.has_moving_noise() { 0.0 } else { ((snr_gained - 1.5).max(0.0) * 0.35).min(max_budget) };
        let speech_after_pg = post.hp_speech_db + pre_gain;
        let noise_after_pg = post.hp_p25 + pre_gain;
        let comp = if budget < 1.0 {
            let ct = (speech_after_pg + 6.0).max(post.peak_p95 + pre_gain - 1.0).clamp(-16.0, -3.0);
            format!("acompressor=detection=rms:threshold={ct:.1}dB:ratio=1.3:attack=25:release=260:knee=1.2:makeup=0dB")
        } else {
            let ratio = 1.6_f64;
            let ct = (speech_after_pg - budget / (1.0 - 1.0 / ratio)).max(noise_after_pg + 5.0).clamp(-28.0, -6.0);
            let makeup = (budget * 0.4).min(2.0);
            format!(
                "acompressor=detection=rms:threshold={ct:.1}dB:ratio={ratio:.1}:attack=20:release=260:knee=4:makeup={makeup:.1}dB"
            )
        };
        return format!(
            "volume={pre_gain:.2}dB,\
             {comp},\
             alimiter=limit={LIMITER_CEILING}:attack=5:release=60:level=disabled:latency=1"
        );
    }

    let pre_gain = if post.hp_speech_db < SPEECH_FLOOR_DB || post_snr < MIN_SNR_DB {
        0.0
    } else {
        (target - post.hp_speech_db).clamp(-6.0, max_gain)
    };

    let (gate1, eq, eq_wide, comp1, comp2, comp1_wide, comp2_wide, gate2) = match strength {
        Strength::Light => (
            "agate=threshold=-35dB:ratio=1.9:range=-6dB:attack=2:release=240:knee=6",
            "equalizer=f=260:t=q:w=1.2:g=-1.2,equalizer=f=3000:t=q:w=1.2:g=1.5",
            "equalizer=f=260:t=q:w=1.2:g=-0.8,equalizer=f=2600:t=q:w=1.2:g=0.8",
            "acompressor=threshold=-24dB:ratio=1.8:attack=22:release=320:knee=5:makeup=2.5dB",
            "acompressor=threshold=-16dB:ratio=2.0:attack=6:release=110:knee=4:makeup=2.0dB",
            "acompressor=threshold=-30dB:ratio=2.0:attack=22:release=320:knee=6:makeup=4.5dB",
            "acompressor=threshold=-19dB:ratio=2.4:attack=6:release=110:knee=4:makeup=6.5dB",
            "agate=threshold=-33dB:ratio=1.9:range=-6dB:attack=2:release=240:knee=6",
        ),
        Strength::Normal => (
            "agate=threshold=-34dB:ratio=2.2:range=-10dB:attack=2:release=220:knee=6",
            "equalizer=f=260:t=q:w=1.2:g=-2.0,equalizer=f=3000:t=q:w=1.2:g=2.4",
            "equalizer=f=260:t=q:w=1.2:g=-1.2,equalizer=f=2600:t=q:w=1.2:g=1.2",
            "acompressor=threshold=-25dB:ratio=2.2:attack=18:release=280:knee=5:makeup=3.5dB",
            "acompressor=threshold=-16dB:ratio=2.4:attack=5:release=100:knee=4:makeup=2.5dB",
            "acompressor=threshold=-32dB:ratio=2.8:attack=18:release=280:knee=6:makeup=7.5dB",
            "acompressor=threshold=-18dB:ratio=3.2:attack=5:release=100:knee=4:makeup=7.0dB",
            "agate=threshold=-32dB:ratio=2.2:range=-9dB:attack=2:release=220:knee=6",
        ),
        Strength::Strong => (
            "agate=threshold=-33.5dB:ratio=2.5:range=-13dB:attack=2:release=200:knee=6",
            "equalizer=f=280:t=q:w=1.2:g=-2.6,equalizer=f=3200:t=q:w=1.2:g=2.8",
            "equalizer=f=260:t=q:w=1.2:g=-1.5,equalizer=f=2600:t=q:w=1.2:g=1.5",
            "acompressor=threshold=-26dB:ratio=2.6:attack=15:release=250:knee=5:makeup=4.5dB",
            "acompressor=threshold=-16dB:ratio=2.8:attack=4:release=90:knee=4:makeup=3.0dB",
            "acompressor=threshold=-34dB:ratio=3.4:attack=15:release=250:knee=6:makeup=9.5dB",
            "acompressor=threshold=-18dB:ratio=4.0:attack=4:release=90:knee=4:makeup=7.5dB",
            "agate=threshold=-31.5dB:ratio=2.5:range=-12dB:attack=2:release=200:knee=6",
        ),
    };

    let wide_speech = orig.pause_spread() >= 12.0 || orig.floor_drift >= 16.0 || post.active_spread >= 20.0;
    if wide_speech {
        format!(
            "volume={pre_gain:.2}dB,\
             {eq_wide},\
             {comp1_wide},\
             {comp2_wide},\
             highpass=f={hp}:p=2,\
             alimiter=limit={LIMITER_CEILING}:attack=5:release=60:level=disabled:latency=1"
        )
    } else {
        format!(
            "volume={pre_gain:.2}dB,\
             {gate1},\
             {eq},\
             {comp1},\
             {comp2},\
             highpass=f={hp}:p=2,\
             {gate2},\
             alimiter=limit={LIMITER_CEILING}:attack=5:release=60:level=disabled:latency=1"
        )
    }
}

/// Scans a 16-bit PCM WAV file in 50 ms windows without loading the whole file into memory.
fn measure_wav(path: &Path) -> Result<Profile> {
    let bad = || Error::bad_file(path, "not a 16-bit PCM wav file");
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut start = [0; 12];
    file.read_exact(&mut start).map_err(|_| bad())?;
    if &start[..4] != b"RIFF" || &start[8..] != b"WAVE" {
        return Err(bad());
    }
    let (mut at, mut channels) = (12_u64, 0_u16);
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
                let bits = u16::from_le_bytes([fmt[14], fmt[15]]);
                if channels == 0 || channels > 2 || bits != 16 {
                    return Err(bad());
                }
            }
            b"data" => {
                if channels == 0 {
                    return Err(bad());
                }
                break (at + 8, length.min(size.saturating_sub(at + 8)));
            }
            _ => {}
        }
        at += 8 + length + length % 2;
    };

    let frame_bytes = usize::from(channels) * 2;
    let total_samples = data_bytes / frame_bytes as u64;
    file.seek(SeekFrom::Start(data_start))?;
    let mut reader = BufReader::new(file.take(data_bytes));
    let mut buf = vec![0_u8; WINDOW_SAMPLES * frame_bytes];
    let mut raw_levels = Vec::new();
    let mut hp_levels = Vec::new();
    let mut peak_levels = Vec::new();
    // 1-pole ~100 Hz high-pass matching the ffmpeg highpass stage so low-frequency rumble does not inflate noise.
    let mut hp = HighPass::default();
    loop {
        let mut filled = 0;
        while filled < buf.len() {
            let n = reader.read(&mut buf[filled..])?;
            if n == 0 {
                break;
            }
            filled += n;
        }
        let frames = filled / frame_bytes;
        if frames == 0 {
            break;
        }
        if frames < WINDOW_SAMPLES / 2 && !hp_levels.is_empty() {
            break;
        }
        let (raw_pow, hp_pow, peak) = hp.window_stats(&buf[..frames * frame_bytes], channels);
        raw_levels.push(10.0 * raw_pow.max(SILENCE_POWER).log10());
        hp_levels.push(10.0 * hp_pow.max(SILENCE_POWER).log10());
        peak_levels.push(20.0 * peak.max(SILENCE_PEAK).log10());
        if filled < buf.len() {
            break;
        }
    }

    if hp_levels.is_empty() {
        return Ok(Profile {
            samples: total_samples,
            raw_noise_db: -55.0,
            raw_p25: -52.0,
            raw_p70: -24.0,
            raw_speech_db: -20.0,
            hp_noise_db: -55.0,
            hp_p25: -52.0,
            hp_p70: -24.0,
            hp_speech_db: -20.0,
            hp_p05: -55.0,
            hp_p30: -50.0,
            peak_p95: -6.0,
            floor_drift: 0.0,
            active_spread: 0.0,
            raw_minus_hp_pause: 0.0,
        });
    }

    // 2-second overlapping chunk noise-floor drift (step 1 s = 20 windows, width 2 s = 40 windows).
    let mut chunk_floors = Vec::new();
    let mut c = 0;
    while c + 40 <= hp_levels.len() {
        let mut slice = hp_levels[c..c + 40].to_vec();
        chunk_floors.push(percentile(&mut slice, 15));
        c += 20;
    }
    let floor_drift = if chunk_floors.len() >= 3 {
        let hi = percentile(&mut chunk_floors, 90);
        let lo = percentile(&mut chunk_floors, 10);
        hi - lo
    } else {
        0.0
    };

    let mut raw_sorted = raw_levels.clone();
    let mut hp_sorted = hp_levels.clone();
    let mut peak_sorted = peak_levels;
    let raw_noise_db = percentile(&mut raw_sorted, 10);
    let raw_p25 = percentile(&mut raw_sorted, 25);
    let raw_p70 = percentile(&mut raw_sorted, 70);
    let raw_speech_db = percentile(&mut raw_sorted, 90);
    let hp_p05 = percentile(&mut hp_sorted, 5);
    let hp_noise_db = percentile(&mut hp_sorted, 10);
    let hp_p25 = percentile(&mut hp_sorted, 25);
    let hp_p30 = percentile(&mut hp_sorted, 30);
    let hp_p70 = percentile(&mut hp_sorted, 70);
    let hp_speech_db = percentile(&mut hp_sorted, 90);
    let peak_p95 = percentile(&mut peak_sorted, 95);

    let mut pause_diffs: Vec<f64> =
        raw_levels.iter().zip(&hp_levels).filter(|(_, hp)| **hp <= hp_p30).map(|(r, h)| r - h).collect();
    let raw_minus_hp_pause = if pause_diffs.is_empty() { 0.0 } else { percentile(&mut pause_diffs, 50) };

    let mut active: Vec<f64> = hp_levels.iter().copied().filter(|&v| v > hp_noise_db + 8.0).collect();
    let active_spread = if active.len() >= 10 {
        let hi = percentile(&mut active, 90);
        let lo = percentile(&mut active, 15);
        hi - lo
    } else {
        0.0
    };

    Ok(Profile {
        samples: total_samples,
        raw_noise_db,
        raw_p25,
        raw_p70,
        raw_speech_db,
        hp_noise_db,
        hp_p25,
        hp_p70,
        hp_speech_db,
        hp_p05,
        hp_p30,
        peak_p95,
        floor_drift,
        active_spread,
        raw_minus_hp_pause,
    })
}

fn percentile(values: &mut [f64], pct: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    let idx = (values.len() * pct / 100).min(values.len() - 1);
    values[idx]
}

/// First-order high-pass filter (~100 Hz at 48 kHz: alpha = 1 / (1 + 2*pi*100/48000) ≈ 0.987).
#[derive(Default)]
struct HighPass {
    prev_in: f64,
    prev_out: f64,
}

impl HighPass {
    fn step(&mut self, x: f64) -> f64 {
        const ALPHA: f64 = 0.987;
        let y = ALPHA * (self.prev_out + x - self.prev_in);
        self.prev_in = x;
        self.prev_out = y;
        y
    }

    fn window_stats(&mut self, bytes: &[u8], channels: u16) -> (f64, f64, f64) {
        let (mut raw_sum, mut hp_sum, mut peak) = (0.0, 0.0, 0.0_f64);
        let frames = bytes.len() / (usize::from(channels) * 2);
        if channels == 2 {
            for frame in bytes.as_chunks::<4>().0 {
                let l = f64::from(i16::from_le_bytes([frame[0], frame[1]]));
                let r = f64::from(i16::from_le_bytes([frame[2], frame[3]]));
                let x = (l + r) / 65536.0;
                peak = peak.max(x.abs());
                raw_sum += x * x;
                let y = self.step(x);
                hp_sum += y * y;
            }
        } else {
            for frame in bytes.as_chunks::<2>().0 {
                let x = f64::from(i16::from_le_bytes(*frame)) / 32768.0;
                peak = peak.max(x.abs());
                raw_sum += x * x;
                let y = self.step(x);
                hp_sum += y * y;
            }
        }
        let denom = frames.max(1) as f64;
        (raw_sum / denom, hp_sum / denom, peak)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Wav;

    fn rms_db(samples: &[f64]) -> f64 {
        let mean = samples.iter().map(|s| s * s).sum::<f64>() / samples.len().max(1) as f64;
        10.0 * mean.max(SILENCE_POWER).log10()
    }

    fn win_rms(samples: &[f64], win: usize) -> Vec<f64> {
        samples.chunks_exact(win).map(rms_db).collect()
    }

    fn pct(mut arr: Vec<f64>, q: usize) -> f64 {
        percentile(&mut arr, q)
    }

    fn synth_wav(path: &Path, expr: &str, stop: &Stop) {
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", expr, "-ar", "48000", "-ac", "2", "-c:a", "pcm_s16le", path])
            .wait(stop)
            .unwrap();
    }

    /// Generates a synthetic 12-second speech-like voice with 4 Hz syllable modulation,
    /// shifting vowel/consonant formants, and clear pauses (`0.0..0.8`, `2.6..3.6`, `5.4..6.4`, `8.2..9.2`, `11.0..12.0`).
    fn synth_speech_wav(path: &Path, stop: &Stop) {
        let expr = "aevalsrc='\
            0.14*(sin(2*PI*(185+45*sin(2*PI*3.2*t))*t)\
            +0.65*sin(2*PI*(680+260*sin(2*PI*4.1*t))*t)\
            +0.35*sin(2*PI*(2100+450*sin(2*PI*5.3*t))*t))\
            *(0.55+0.45*sin(2*PI*3.8*t))\
            *(between(t,0.8,2.6)+between(t,3.6,5.4)+between(t,6.4,8.2)+between(t,9.2,11.0))\
            ':s=48000:d=12";
        synth_wav(path, expr, stop);
    }

    fn band_db(path: &Path, af: &str, tmp: &Path, stop: &Stop) -> f64 {
        Run::ffmpeg(arguments!["-i", path, "-af", af, "-ar", "48000", "-ac", "1", "-c:a", "pcm_s16le", tmp])
            .wait(stop)
            .unwrap();
        let mono = Wav::read(tmp).unwrap().mono();
        rms_db(&mono)
    }

    fn mix_relative(speech: &Path, bg: &Path, rel_db: f64, out: &Path, stop: &Stop) {
        let sp = Wav::read(speech).unwrap().mono();
        let bm = Wav::read(bg).unwrap().mono();
        let sp_lvl = pct(win_rms(&sp, WINDOW_SAMPLES), 90);
        let bg_lvl = pct(win_rms(&bm, WINDOW_SAMPLES), 90);
        let gain = (sp_lvl + rel_db) - bg_lvl;
        let graph = format!("[1:a]volume={gain:.2}dB[b];[0:a][b]amix=inputs=2:normalize=0:duration=first[o]");
        Run::ffmpeg(arguments![
            "-i",
            speech,
            "-i",
            bg,
            "-filter_complex",
            &graph,
            "-map",
            "[o]",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            out
        ])
        .wait(stop)
        .unwrap();
    }

    fn speech_pause_masks(clean_speech: &Path) -> (Vec<usize>, Vec<usize>) {
        let mono = Wav::read(clean_speech).unwrap().mono();
        let w = win_rms(&mono, WINDOW_SAMPLES);
        let p90 = pct(w.clone(), 90);
        let pauses: Vec<usize> = w.iter().enumerate().filter(|(_, v)| **v <= p90 - 20.0).map(|(i, _)| i).collect();
        let active: Vec<usize> = w.iter().enumerate().filter(|(_, v)| **v >= p90 - 10.0).map(|(i, _)| i).collect();
        (pauses, active)
    }

    #[test]
    fn clearer_voice_reduces_noise_and_spread_with_zero_time_shift() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let source = home.path().join("source.wav");
        // 55 Hz rumble + 180 Hz steady hum + quiet phrase (1.0..2.2s) + loud phrase (3.0..4.2s) + pauses
        let expr = "aevalsrc='\
            0.03*sin(2*PI*55*t)+0.008*sin(2*PI*180*t)\
            +(0.05*sin(2*PI*240*t)+0.03*sin(2*PI*720*t))*between(t,1.0,2.2)\
            +(0.28*sin(2*PI*240*t)+0.16*sin(2*PI*720*t))*between(t,3.0,4.2)\
            ':s=48000:d=5.2";
        synth_wav(&source, expr, &stop);

        let before = Wav::read(&source).unwrap().mono();
        let pause_before = rms_db(&before[10_000..40_000]);
        let quiet_before = rms_db(&before[55_000..95_000]);
        let loud_before = rms_db(&before[150_000..190_000]);
        let spread_before = (loud_before - quiet_before).abs();
        assert!(spread_before > 12.0, "test fixture has wide loudness spread: {spread_before:.1}");

        for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
            let target = home.path().join(format!("out-{}.wav", strength.name()));
            clear_voice(&source, &target, strength, &stop).unwrap();
            let after = Wav::read(&target).unwrap().mono();
            assert_eq!(after.len(), before.len(), "exact sample length preserved for {strength:?}");

            let pause_after = rms_db(&after[10_000..40_000]);
            let quiet_after = rms_db(&after[55_000..95_000]);
            let loud_after = rms_db(&after[150_000..190_000]);
            let spread_after = (loud_after - quiet_after).abs();
            assert!(
                pause_after < pause_before - 10.0,
                "{strength:?}: pause noise {pause_after:.1} dB should drop well below {pause_before:.1} dB"
            );
            assert!(
                spread_after < spread_before - 3.0,
                "{strength:?}: spread {spread_after:.1} dB should narrow from {spread_before:.1} dB"
            );
        }

        // Exact onset timing check on a sharp 1 kHz burst at t=2.0s
        let step_src = home.path().join("step.wav");
        let step_expr = "aevalsrc='0.25*sin(2*PI*1000*t)*between(t,2.0,2.2)+0.003*sin(2*PI*60*t)':s=48000:d=4";
        synth_wav(&step_src, step_expr, &stop);
        let ref_mono = Wav::read(&step_src).unwrap().mono();
        let ref_onset = ref_mono.iter().position(|s| s.abs() > 0.05).unwrap();
        for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
            let target = home.path().join(format!("step-{}.wav", strength.name()));
            clear_voice(&step_src, &target, strength, &stop).unwrap();
            let tst = Wav::read(&target).unwrap().mono();
            assert_eq!(tst.len(), ref_mono.len());
            let peak = tst.iter().map(|s| s.abs()).fold(0.0_f64, f64::max);
            let tst_onset = tst.iter().position(|s| s.abs() > peak * 0.15).unwrap();
            let shift = ref_onset.abs_diff(tst_onset);
            assert!(shift <= 24, "{strength:?}: onset shifted by {shift} samples (> 0.5 ms)");
        }
    }

    #[test]
    fn soft_phrase_starts_are_kept_and_light_is_gentlest() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let source = home.path().join("soft_starts.wav");
        // Quiet room tone (~-54 dBFS) plus 4 phrases starting with soft 40 ms onsets (-14 dB below phrase body).
        let expr = "aevalsrc='\
            0.0025*sin(2*PI*140*t)+0.0018*sin(2*PI*290*t)\
            +((0.025*between(t,1.00,1.04)+0.13*between(t,1.04,2.20))\
            +(0.025*between(t,3.00,3.04)+0.13*between(t,3.04,4.20))\
            +(0.025*between(t,5.00,5.04)+0.13*between(t,5.04,6.20))\
            +(0.025*between(t,7.00,7.04)+0.13*between(t,7.04,8.20)))\
            *(sin(2*PI*(200+40*sin(2*PI*3.5*t))*t)+0.5*sin(2*PI*(850+220*sin(2*PI*4.5*t))*t))\
            ':s=48000:d=9.2";
        synth_wav(&source, expr, &stop);
        let ref_mono = Wav::read(&source).unwrap().mono();
        let ref10 = win_rms(&ref_mono, 480);

        let phrase_starts = [1.00_f64, 3.00, 5.00, 7.00];
        let mut pause_depths = [0.0_f64; 3];
        for (idx, strength) in [Strength::Light, Strength::Normal, Strength::Strong].into_iter().enumerate() {
            let out = home.path().join(format!("soft-{}.wav", strength.name()));
            clear_voice(&source, &out, strength, &stop).unwrap();
            let tst = Wav::read(&out).unwrap().mono();
            let tst10 = win_rms(&tst, 480);
            let gains: Vec<f64> = tst10.iter().zip(&ref10).filter(|(_, r)| **r > -90.0).map(|(t, r)| t - r).collect();
            let depth = pct(gains.clone(), 5) - pct(gains, 50);
            pause_depths[idx] = depth;

            // Measure first 40 ms of each phrase relative to the phrase body (next 500 ms).
            let mut onset_changes = Vec::new();
            for t0 in phrase_starts {
                let s0 = (t0 * 48_000.0) as usize;
                let s40 = s0 + 1920;
                let sbody = s40 + 24_000;
                let before_rel = rms_db(&ref_mono[s0..s40]) - rms_db(&ref_mono[s40..sbody]);
                let after_rel = rms_db(&tst[s0..s40]) - rms_db(&tst[s40..sbody]);
                onset_changes.push(after_rel - before_rel);
            }
            let p10_onset = pct(onset_changes, 10);
            assert!(
                p10_onset >= -3.0,
                "{strength:?}: first 40 ms of phrase lost {:.1} dB (must not exceed 3.0 dB)",
                -p10_onset
            );
        }

        // Light must be the gentlest of the three (smallest pause depth magnitude).
        assert!(
            pause_depths[0].abs() <= pause_depths[1].abs() + 0.5
                && pause_depths[1].abs() <= pause_depths[2].abs() + 0.5,
            "pause depths must stay ordered light <= normal <= strong: {pause_depths:?}"
        );
    }

    #[test]
    fn two_speakers_far_never_falls_further_behind_close() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let source = home.path().join("two_speakers.wav");
        // Alternating close speaker (0.4..2.8s, 6.4..8.8s) and far speaker (-16 to -22 dB quieter, 3.2..5.8s, 9.2..11.8s)
        // with quiet steady room tone (~-66 dBFS).
        let expr = "aevalsrc='\
            0.0007*sin(2*PI*120*t)+0.0005*sin(2*PI*260*t)\
            +0.20*(sin(2*PI*(190+45*sin(2*PI*3.4*t))*t)+0.6*sin(2*PI*(780+250*sin(2*PI*4.3*t))*t))\
                *(between(t,0.4,1.5)+between(t,1.8,2.8)+between(t,6.4,7.5)+between(t,7.8,8.8))\
            +0.025*(sin(2*PI*(210+35*sin(2*PI*3.1*t))*t)+0.4*sin(2*PI*(700+180*sin(2*PI*4.0*t))*t))\
                *(between(t,3.2,4.1)+between(t,9.2,10.1))\
            +0.014*(sin(2*PI*(210+35*sin(2*PI*3.1*t))*t)+0.4*sin(2*PI*(700+180*sin(2*PI*4.0*t))*t))\
                *(between(t,4.5,5.6)+between(t,10.5,11.6))\
            ':s=48000:d=12.0";
        synth_wav(&source, expr, &stop);
        let ref_mono = Wav::read(&source).unwrap().mono();
        let close_windows = |m: &[f64]| {
            let mut v = win_rms(&m[19_200..134_400], WINDOW_SAMPLES);
            v.extend(win_rms(&m[307_200..422_400], WINDOW_SAMPLES));
            pct(v, 85)
        };
        let far_words = [(3.25, 4.05), (4.55, 5.55), (9.25, 10.05), (10.55, 11.55)];
        let close_before = close_windows(&ref_mono);
        let far_before_gaps: Vec<f64> = far_words
            .iter()
            .map(|&(a, b)| close_before - rms_db(&ref_mono[(a * 48_000.0) as usize..(b * 48_000.0) as usize]))
            .collect();

        for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
            let out = home.path().join(format!("two-{}.wav", strength.name()));
            clear_voice(&source, &out, strength, &stop).unwrap();
            let tst = Wav::read(&out).unwrap().mono();
            let close_after = close_windows(&tst);
            for (idx, &(a, b)) in far_words.iter().enumerate() {
                let far_after = rms_db(&tst[(a * 48_000.0) as usize..(b * 48_000.0) as usize]);
                let gap_after = close_after - far_after;
                let gap_before = far_before_gaps[idx];
                assert!(
                    gap_after <= gap_before + 0.5,
                    "{strength:?} far word {idx}: gap widened from {gap_before:.1} dB to {gap_after:.1} dB"
                );
            }
            // Peak gap on the louder far word should narrow clearly.
            let loudest_after = close_after - rms_db(&tst[(3.25 * 48_000.0) as usize..(4.05 * 48_000.0) as usize]);
            assert!(
                loudest_after < far_before_gaps[0] - 2.0,
                "{strength:?}: far speaker gap should narrow ({:.1} -> {loudest_after:.1} dB)",
                far_before_gaps[0]
            );
        }
    }

    #[test]
    fn background_music_keeps_snr_bass_and_low_gain_swing() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let speech = home.path().join("speech.wav");
        let music = home.path().join("music.wav");
        synth_speech_wav(&speech, &stop);
        // Synthetic harmonic chord + 65 Hz sub-bass line.
        let music_expr = "aevalsrc='\
            0.14*sin(2*PI*65.4*t)+0.10*sin(2*PI*130.8*t)\
            +0.09*(sin(2*PI*261.6*t)+sin(2*PI*329.6*t)+sin(2*PI*392.0*t)+0.5*sin(2*PI*523.2*t))\
            *(0.8+0.2*sin(2*PI*0.8*t))\
            ':s=48000:d=12";
        synth_wav(&music, music_expr, &stop);
        let (pauses, active) = speech_pause_masks(&speech);

        for rel in [-18.0, -10.0, -4.0] {
            let mix = home.path().join(format!("mix_m{}.wav", (-rel) as i32));
            mix_relative(&speech, &music, rel, &mix, &stop);
            let before = Wav::read(&mix).unwrap().mono();
            let rl = win_rms(&before, WINDOW_SAMPLES);
            let snr_before =
                pct(active.iter().map(|&i| rl[i]).collect(), 50) - pct(pauses.iter().map(|&i| rl[i]).collect(), 50);
            let btmp = home.path().join("band.wav");
            let b2m_before = band_db(&mix, "lowpass=f=100:p=2", &btmp, &stop)
                - band_db(&mix, "bandpass=f=1000:width_type=h:w=1500", &btmp, &stop);

            for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
                let out = home.path().join(format!("out_m{}_{}.wav", (-rel) as i32, strength.name()));
                clear_voice(&mix, &out, strength, &stop).unwrap();
                let after = Wav::read(&out).unwrap().mono();
                assert_eq!(after.len(), before.len());
                let tl = win_rms(&after, WINDOW_SAMPLES);
                let snr_after =
                    pct(active.iter().map(|&i| tl[i]).collect(), 50) - pct(pauses.iter().map(|&i| tl[i]).collect(), 50);
                let gains: Vec<f64> = tl.iter().zip(&rl).map(|(t, r)| t - r).collect();
                let swing = pct(gains.clone(), 95) - pct(gains, 5);
                let b2m_after = band_db(&out, "lowpass=f=100:p=2", &btmp, &stop)
                    - band_db(&out, "bandpass=f=1000:width_type=h:w=1500", &btmp, &stop);
                let bass_change = b2m_after - b2m_before;

                assert!(
                    snr_after >= snr_before - 0.1,
                    "music {rel}dB {strength:?}: SNR worsened {snr_before:.1} -> {snr_after:.1} dB"
                );
                assert!(swing <= 15.0, "music {rel}dB {strength:?}: gain swing {swing:.1} dB > 15 dB");
                assert!(
                    bass_change >= -3.0,
                    "music {rel}dB {strength:?}: bass lost {bass_change:.1} dB relative to midrange"
                );
            }
        }
    }

    #[test]
    fn moving_wind_and_traffic_never_worsen_snr_or_pump() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let speech = home.path().join("speech.wav");
        synth_speech_wav(&speech, &stop);
        let (pauses, active) = speech_pause_masks(&speech);

        // Synthetic gusting wind (band-limited pink noise with slow gust swells) and passing traffic
        // (broadband pink noise modulated by passing-car swells).
        let wind = home.path().join("wind.wav");
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=a=0.18:c=pink:r=48000:d=12:seed=42,bandpass=f=700:width_type=h:w=1200,tremolo=f=0.45:d=0.75",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            &wind
        ])
        .wait(&stop)
        .unwrap();

        let traffic = home.path().join("traffic.wav");
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=a=0.18:c=pink:r=48000:d=12:seed=43,lowpass=f=3500,tremolo=f=0.35:d=0.85",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            &traffic
        ])
        .wait(&stop)
        .unwrap();

        for (kind, noise_path) in [("wind", &wind), ("traffic", &traffic)] {
            for rel in [-14.0, -6.0] {
                let mix = home.path().join(format!("mix_{kind}_{}.wav", (-rel) as i32));
                mix_relative(&speech, noise_path, rel, &mix, &stop);
                let before = Wav::read(&mix).unwrap().mono();
                let rl = win_rms(&before, WINDOW_SAMPLES);
                let snr_before =
                    pct(active.iter().map(|&i| rl[i]).collect(), 50) - pct(pauses.iter().map(|&i| rl[i]).collect(), 50);

                for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
                    let out = home.path().join(format!("out_{kind}_{}_{}.wav", (-rel) as i32, strength.name()));
                    clear_voice(&mix, &out, strength, &stop).unwrap();
                    let after = Wav::read(&out).unwrap().mono();
                    assert_eq!(after.len(), before.len());
                    let tl = win_rms(&after, WINDOW_SAMPLES);
                    let snr_after = pct(active.iter().map(|&i| tl[i]).collect(), 50)
                        - pct(pauses.iter().map(|&i| tl[i]).collect(), 50);
                    let gains: Vec<f64> = tl.iter().zip(&rl).map(|(t, r)| t - r).collect();
                    let swing = pct(gains.clone(), 95) - pct(gains, 5);

                    assert!(
                        snr_after >= snr_before - 0.1,
                        "{kind} {rel}dB {strength:?}: SNR worsened {snr_before:.1} -> {snr_after:.1} dB"
                    );
                    assert!(swing <= 15.0, "{kind} {rel}dB {strength:?}: gain swing {swing:.1} dB > 15 dB");
                }
            }
        }
    }

    #[test]
    fn clean_speech_with_low_steady_floor_never_shrinks_gap() {
        let home = tempfile::tempdir().unwrap();
        let stop = Stop::default();
        let speech = home.path().join("clean_speech.wav");
        let room = home.path().join("room_floor.wav");
        synth_speech_wav(&speech, &stop);
        Run::ffmpeg(arguments![
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=a=0.1:c=pink:r=48000:d=12:seed=77",
            "-ac",
            "2",
            "-c:a",
            "pcm_s16le",
            &room
        ])
        .wait(&stop)
        .unwrap();

        // Low steady room floors (-26 dB like phone room recording and -32 dB like quiet studio recording):
        // p90 - p10 across 50 ms windows must never shrink on any strength (catches makeup lifting room hiss).
        for rel in [-26.0, -32.0] {
            let mix = home.path().join(format!("clean_floor_{}.wav", (-rel) as i32));
            mix_relative(&speech, &room, rel, &mix, &stop);
            let before = Wav::read(&mix).unwrap().mono();
            let rl = win_rms(&before, WINDOW_SAMPLES);
            let gap_before = pct(rl.clone(), 90) - pct(rl, 10);

            for strength in [Strength::Light, Strength::Normal, Strength::Strong] {
                let out = home.path().join(format!("clean_out_{}_{}.wav", (-rel) as i32, strength.name()));
                clear_voice(&mix, &out, strength, &stop).unwrap();
                let after = Wav::read(&out).unwrap().mono();
                assert_eq!(after.len(), before.len());
                let tl = win_rms(&after, WINDOW_SAMPLES);
                let gap_after = pct(tl.clone(), 90) - pct(tl, 10);
                assert!(
                    gap_after >= gap_before - 0.1,
                    "clean floor {rel}dB {strength:?}: p90-p10 gap shrank {gap_before:.1} -> {gap_after:.1} dB"
                );
            }
        }
    }
}
