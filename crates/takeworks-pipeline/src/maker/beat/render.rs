//! Renders a beat-synced montage at exact 30 fps (`web/footage.mp4`) and mixes the song with
//! ducked original radio/video voice lines (`build/mix.wav`, `build/voice.wav`, `build/bed.wav`).

use std::{
    collections::BTreeSet,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::{Map, Value, json};
use takeworks_cut::Piece;
use takeworks_programs::{Run, Stop, arguments};
use takeworks_sound::Wav;
use takeworks_video::{CutNarration, CutScene, Sentence};

use super::{BEAT_FPS, BeatSource, PlacedVoice, SongWindow, TimedMontage, TimedShot};
use crate::{
    Error, Result,
    maker::{Maker, voice::read_json, write_json},
    work::busy,
};

/// Maximum parallel ffmpeg shot encodes so the shared machine stays responsive.
const RENDER_WORKERS: usize = 3;
/// Loudness target for final beat montage audio (`~-14 LUFS`, true peak `< -1 dBTP`).
const LOUDNORM: &str = "loudnorm=I=-14:TP=-1.5:LRA=11";

impl Maker {
    /// Cuts every shot to exact 30 fps frame counts, mixes song + ducked voices, and prepares the page.
    pub(in crate::maker) async fn cut_to_beat(&self) -> Result<()> {
        let folder = self.production.folder();
        let build = folder.join("build");
        let web = self.production.web();
        fs::create_dir_all(&web)?;

        let sources: Vec<BeatSource> = read_json(&build.join("beat-sources.json"))?;
        let song: SongWindow = read_json(&build.join("beat-song.json"))?;
        let montage: TimedMontage = read_json(&build.join("beat-plan.json"))?;
        let frame = self.production.read(|video| video.frame());

        self.production.step(&format!("Cutting {} shots to the beat", montage.shots.len()));
        let (build_v, web_v, sources_v, shots_v) = (build.clone(), web.clone(), sources.clone(), montage.shots.clone());
        busy(move |stop| render_video_shots(&build_v, &web_v, &sources_v, &shots_v, frame.width, frame.height, stop))
            .await?;

        self.production.step("Mixing song and original voices");
        let (folder_a, build_a, sources_a, song_a, voices_a, total_dur) = (
            folder.clone(),
            build.clone(),
            sources.clone(),
            song.clone(),
            montage.voices.clone(),
            montage.total_duration,
        );
        busy(move |stop| render_audio_mix(&folder_a, &build_a, &sources_a, &song_a, &voices_a, total_dur, stop))
            .await?;

        let pieces: Vec<Piece> = montage
            .shots
            .iter()
            .map(|shot| Piece {
                part: shot.source,
                from: (shot.trim_start * BEAT_FPS).round() as usize,
                count: shot.frames,
                at: shot.start_frame,
            })
            .collect();
        write_json(&build.join("pieces.json"), &pieces)?;

        let sentences: Vec<Sentence> = montage
            .voices
            .iter()
            .map(|v| Sentence {
                text: v.text.clone(),
                start: super::super::rounded(v.at, 3),
                end: super::super::rounded(v.at + v.duration, 3),
                words: v.word_times.iter().map(|&t| super::super::rounded(t, 3)).collect(),
                ..Sentence::default()
            })
            .collect();

        // Build chapter scenes for Studio and CutPage (no large subheading bars covering the montage).
        let cut_scenes: Vec<CutScene> = montage
            .chapters
            .iter()
            .map(|ch| {
                let ch_voices: Vec<Value> = montage
                    .voices
                    .iter()
                    .filter(|v| v.chapter == ch.index)
                    .map(|v| json!({"wording": v.text}))
                    .collect();
                let mut other = Map::new();
                other.insert("start".into(), json!(super::super::rounded(ch.start_sec, 3)));
                other.insert("end".into(), json!(super::super::rounded(ch.end_sec, 3)));
                CutScene { name: ch.name.clone(), subheading: String::new(), number: 0, sentence: ch_voices, other }
            })
            .collect();
        let mut narration_other = Map::new();
        narration_other.insert("caption_size".into(), json!(montage.plan.caption_size));
        let narration = CutNarration {
            scenes: cut_scenes,
            stuck: Vec::new(),
            show_captions: montage.plan.show_captions,
            key_words: Vec::new(),
            key_shown: Default::default(),
            other: narration_other,
        };
        let credits = build_credits_line(&sources, &song);

        self.production.change(|video| {
            video.duration = montage.total_duration;
            video.sentences = sentences;
            video.narration = Some(narration);
            video.segments.clear();
            video.recheck.clear();
            video.other.insert("beat_credits".into(), json!(credits));
        });

        self.prepare_page().await
    }
}

/// Builds the single end-credits line naming footage channels and music source.
fn build_credits_line(sources: &[BeatSource], song: &SongWindow) -> String {
    let mut channels = Vec::new();
    let mut seen = BTreeSet::new();
    for s in sources {
        let name = if s.channel.trim().is_empty() { "Footage" } else { s.channel.trim() };
        if seen.insert(name.to_lowercase()) {
            channels.push(name.to_owned());
        }
    }
    let footage = if channels.is_empty() { "Archive".into() } else { channels.join(", ") };
    format!("Footage: {footage}  ·  Music: {}", song.credit_name)
}

/// Encodes every timed shot to exact frame counts and concatenates into `web/footage.mp4`.
fn render_video_shots(
    build: &Path,
    web: &Path,
    sources: &[BeatSource],
    shots: &[TimedShot],
    width: u32,
    height: u32,
    stop: &Stop,
) -> Result<()> {
    let seg_dir = build.join("beat-seg");
    if seg_dir.exists() {
        let _ = fs::remove_dir_all(&seg_dir);
    }
    fs::create_dir_all(&seg_dir)?;

    let jobs: Vec<(usize, TimedShot, PathBuf, f64)> = shots
        .iter()
        .enumerate()
        .map(|(idx, shot)| {
            let part = &sources[shot.source].parts[shot.part];
            let src_file = build.join(&part.folder).join("source.mp4");
            let seek = (shot.trim_start - part.offset).max(0.0);
            (idx, shot.clone(), src_file, seek)
        })
        .collect();

    // Render shots in bounded chunks to keep shared-machine load moderate.
    for chunk in jobs.chunks(RENDER_WORKERS) {
        stop.check()?;
        std::thread::scope(|scope| -> Result<()> {
            let mut handles = Vec::with_capacity(chunk.len());
            for (idx, shot, src_file, seek) in chunk {
                let out_file = seg_dir.join(format!("{idx:03}.mp4"));
                handles
                    .push(scope.spawn(move || encode_one_shot(src_file, *seek, shot, width, height, &out_file, stop)));
            }
            for handle in handles {
                handle.join().map_err(|_| Error::Step("shot worker panicked".into()))??;
            }
            Ok(())
        })?;
    }

    let mut list = String::new();
    for idx in 0..shots.len() {
        let seg = seg_dir.join(format!("{idx:03}.mp4"));
        let escaped = seg.to_string_lossy().replace('\'', "'\\''");
        let _ = writeln!(list, "file '{escaped}'");
    }
    let list_file = seg_dir.join("list.txt");
    fs::write(&list_file, list)?;
    let target = web.join("footage.mp4");
    Run::ffmpeg(arguments![
        "-f",
        "concat",
        "-safe",
        "0",
        "-i",
        &list_file,
        "-c",
        "copy",
        "-movflags",
        "+faststart",
        &target
    ])
    .patience(Duration::from_secs(180))
    .wait(stop)?;
    Ok(())
}

/// Encodes one shot with black-bar removal, vertical framing around `focus_x`, gentle zoom, and exact frame count.
fn encode_one_shot(src: &Path, seek: f64, shot: &TimedShot, w: u32, h: u32, out: &Path, stop: &Stop) -> Result<()> {
    let f = shot.frames.max(1);
    let box_ = shot.active_box;
    let active_w = (box_.x1 - box_.x0).clamp(0.2, 1.0);
    let active_h = (box_.y1 - box_.y0).clamp(0.2, 1.0);
    // Step 1: crop out any black letterbox/pillarbox bars from the original.
    let strip_bars = format!(
        "crop=floor(iw*{active_w:.5}/2)*2:floor(ih*{active_h:.5}/2)*2:floor(iw*{:.5}/2)*2:floor(ih*{:.5}/2)*2",
        box_.x0.clamp(0.0, 0.8),
        box_.y0.clamp(0.0, 0.8)
    );
    // Step 2: crop to exact target aspect ratio centered on `focus_x` (never leaving black bars).
    let aspect = f64::from(w) / f64::from(h);
    let focus_x = shot.focus_x.clamp(0.0, 1.0);
    let frame_crop = format!(
        "crop='min(iw,ih*{aspect:.6})':'min(ih,iw/{aspect:.6})':'max(0,min(iw-ow,iw*{focus_x:.4}-ow/2))':'(ih-oh)/2'"
    );
    // Step 3: subtle Ken Burns push-in (4% over the shot) via overscaled zoompan -> exact w x h at 30 fps.
    let over_w = ((f64::from(w) * 1.15).round() as u32 / 2) * 2;
    let over_h = ((f64::from(h) * 1.15).round() as u32 / 2) * 2;
    let push = format!(
        "scale={over_w}:{over_h}:flags=lanczos,zoompan=z='1.0+0.04*on/{f}':x='(iw-iw/zoom)/2':y='(ih-ih/zoom)/2':d=1:s={w}x{h}:fps=30,setsar=1"
    );
    let hold = if shot.is_last { "tpad=stop_mode=clone:stop_duration=2.0," } else { "" };
    let mut vf = format!("fps=30,{hold}{strip_bars},{frame_crop},{push},eq=contrast=1.05:saturation=1.07");
    if shot.on_drop {
        vf += ",fade=t=in:s=0:n=3:color=white";
    }
    if shot.is_last && f > 24 {
        let fade_start = f - 24;
        let _ = write!(vf, ",fade=t=out:s={fade_start}:n=24");
    }
    Run::ffmpeg(arguments![
        "-ss",
        format!("{seek:.3}"),
        "-i",
        src,
        "-vf",
        vf,
        "-frames:v",
        f.to_string(),
        "-an",
        "-c:v",
        "libx264",
        "-crf",
        "16",
        "-preset",
        "fast",
        "-g",
        "10",
        "-bf",
        "0",
        "-pix_fmt",
        "yuv420p",
        out
    ])
    .patience(Duration::from_secs(120))
    .wait(stop)?;
    Ok(())
}

/// Renders `build/bed.wav`, `build/voice.wav`, `build/fx.wav`, and two-pass loudnorm `build/mix.wav`.
fn render_audio_mix(
    folder: &Path,
    build: &Path,
    sources: &[BeatSource],
    song: &SongWindow,
    voices: &[PlacedVoice],
    total_duration: f64,
    stop: &Stop,
) -> Result<()> {
    let song_path = folder.join(&song.audio_rel);
    let bed_wav = build.join("bed.wav");
    let voice_wav = build.join("voice.wav");
    let fx_wav = build.join("fx.wav");
    let pre_wav = build.join("pre.wav");
    let mix_wav = build.join("mix.wav");

    // 1. Trim the song window with clean fade-in and fade-out -> build/bed.wav.
    let fade_out_start = (total_duration - 1.3).max(0.2);
    let bed_af = format!(
        "atrim={:.4}:{:.4},asetpts=PTS-STARTPTS,afade=t=in:d=0.12,afade=t=out:st={fade_out_start:.3}:d=1.3,aresample=48000,aformat=channel_layouts=stereo,apad,atrim=0:{total_duration:.4}",
        song.start,
        song.start + total_duration + 0.1
    );
    Run::ffmpeg(arguments!["-i", &song_path, "-af", bed_af, "-ar", "48000", "-ac", "2", &bed_wav])
        .patience(Duration::from_secs(120))
        .wait(stop)?;

    // 2. Write silent fx.wav (for Studio timeline stem compatibility).
    let samples_count = (total_duration * 48_000.0).ceil() as usize * 2;
    Wav::write(&fx_wav, 2, &vec![0i16; samples_count])?;

    // 3. Build voice.wav from placed original voice clips (never overlapping).
    if voices.is_empty() {
        Wav::write(&voice_wav, 2, &vec![0i16; samples_count])?;
        two_pass_loudnorm(&bed_wav, &mix_wav, stop)?;
        return Ok(());
    }

    let mut voice_args: Vec<std::ffi::OsString> = Vec::new();
    let mut filter = String::new();
    let mut labels = Vec::new();
    for (i, v) in voices.iter().enumerate() {
        let part = &sources[v.source].parts[v.part];
        let sound_file = build.join(&part.folder).join("sound.wav");
        voice_args.extend(arguments!["-i", sound_file]);
        let trim_a = (v.src_start - part.start).max(0.0);
        let trim_b = (v.src_end - part.start).max(trim_a + 0.1);
        let fade_st = (v.duration - 0.12).max(0.05);
        let delay_ms = (v.at * 1000.0).round().max(0.0) as u64;
        let _ = write!(
            filter,
            "[{i}:a]atrim={trim_a:.3}:{trim_b:.3},asetpts=PTS-STARTPTS,highpass=f=150,lowpass=f=7500,loudnorm=I=-16:TP=-2:LRA=11,afade=t=in:d=0.04,afade=t=out:st={fade_st:.3}:d=0.12,aresample=48000,aformat=channel_layouts=stereo,adelay={delay_ms}:all=1[v{i}];"
        );
        labels.push(format!("[v{i}]"));
    }
    if labels.len() == 1 {
        let _ = write!(filter, "{}apad,atrim=0:{total_duration:.4}[vo]", labels[0]);
    } else {
        let _ = write!(
            filter,
            "{}amix=inputs={}:normalize=0,apad,atrim=0:{total_duration:.4}[vo]",
            labels.join(""),
            labels.len()
        );
    }
    voice_args.extend(arguments!["-filter_complex", filter, "-map", "[vo]", "-ar", "48000", "-ac", "2", &voice_wav]);
    Run::ffmpeg(voice_args).patience(Duration::from_secs(120)).wait(stop)?;

    // 4. Sidechain-duck song under voices and sum cleanly -> pre.wav -> two-pass loudnorm -> mix.wav.
    let duck = format!(
        "[1:a]asplit[v1][v2];[0:a][v1]sidechaincompress=threshold=0.025:ratio=3.2:attack=20:release=260[md];[md][v2]amix=inputs=2:normalize=0:duration=first,atrim=0:{total_duration:.4}[out]"
    );
    Run::ffmpeg(arguments![
        "-i",
        &bed_wav,
        "-i",
        &voice_wav,
        "-filter_complex",
        duck,
        "-map",
        "[out]",
        "-ar",
        "48000",
        "-ac",
        "2",
        &pre_wav
    ])
    .patience(Duration::from_secs(120))
    .wait(stop)?;

    two_pass_loudnorm(&pre_wav, &mix_wav, stop)
}

/// Two-pass `loudnorm=I=-14:TP=-1.5:LRA=11` for accurate integrated loudness and true peak < -1 dBTP.
fn two_pass_loudnorm(input: &Path, output: &Path, stop: &Stop) -> Result<()> {
    let pass1 = Run::ffmpeg(arguments![
        "-v",
        "info",
        "-i",
        input,
        "-af",
        format!("{LOUDNORM}:print_format=json"),
        "-f",
        "null",
        "-"
    ])
    .patience(Duration::from_secs(120))
    .wait(stop)?;
    let stats: Option<std::collections::HashMap<String, String>> = pass1
        .errors
        .rfind('{')
        .zip(pass1.errors.rfind('}'))
        .and_then(|(a, b)| serde_json::from_str(pass1.errors.get(a..=b)?).ok());

    let filter = if let Some(m) = stats {
        let get = |k: &str| m.get(k).map_or("0", String::as_str);
        format!(
            "{LOUDNORM}:measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
            get("input_i"),
            get("input_tp"),
            get("input_lra"),
            get("input_thresh"),
            get("target_offset")
        )
    } else {
        LOUDNORM.to_owned()
    };
    let tmp = output.with_extension("new.wav");
    Run::ffmpeg(arguments!["-i", input, "-af", filter, "-ar", "48000", "-ac", "2", &tmp])
        .patience(Duration::from_secs(120))
        .wait(stop)?;
    fs::rename(tmp, output)?;
    Ok(())
}
