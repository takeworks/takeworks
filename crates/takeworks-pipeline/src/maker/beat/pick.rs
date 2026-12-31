//! Analyzes the song and downloaded footage locally, builds numbered contact sheets, and lets the
//! agent choose ordered chapters, shots, framing and short voice lines.

use std::{
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use image::{Rgb, RgbImage};
use serde_json::Value;
use takeworks_beat::{BeatMap, Clip, Section, SectionKind, analyze_file};
use takeworks_cut::{Loudness, Part as CutPart, Word, plain, settle};
use takeworks_programs::{Run, Stop, arguments};
use takeworks_sound::{Wav, compose_track};
use takeworks_video::{cut_title, requested_seconds};

use super::{
    ActiveBox, BeatCatalog, BeatChapter, BeatPlan, BeatShotCandidate, BeatSource, BeatVoiceLine, ChosenShot,
    ChosenVoice, DEFAULT_BEAT_SECONDS, Pace, RecognizedWord, SongWindow, TimedMontage,
    download::find_named_track,
    timing::{build_timed_montage, fit_song, select_song_window, validate_plan},
};
use crate::{
    Error, Result, answer,
    crew::Turn,
    maker::{Maker, choose::clock, plan::requested_mood, voice::read_json, write_json},
    work::busy,
};

/// Silence added ahead of audio before speech recognition so first syllables are never clipped.
const LEAD: f64 = 0.3;
/// Minimum shot length kept as a candidate, in seconds.
const MIN_SHOT_SECONDS: f64 = 1.1;
/// Shots longer than this are subdivided into multiple candidate moments.
const MAX_SUBSHOT_SECONDS: f64 = 5.0;
/// Kept away from every cut of the original. Cuts are looked for in 8 pictures a second, so one can be off by half of that
/// and a picture of the shot next to it would flash up.
const CUT_MARGIN: f64 = 0.1;
/// Maximum candidates kept per source video.
const MAX_CANDIDATES_PER_SOURCE: usize = 32;
/// Maximum total candidates shown on contact sheets.
const MAX_TOTAL_CANDIDATES: usize = 96;
/// Number of contact sheet cells per page (4 columns x 6 rows).
const CELLS_PER_SHEET: usize = 24;
const SHEET_COLS: u32 = 4;
const CELL_W: u32 = 360;
const CELL_IMG_H: u32 = 202;
const CELL_BAR_H: u32 = 34;
const CELL_H: u32 = CELL_IMG_H + CELL_BAR_H;
/// Pixel brightness threshold treated as black border/blank.
const BLACK_PX: u8 = 18;

impl Maker {
    /// Analyzes the song and footage locally, builds contact sheets, and picks shots & voice lines.
    pub(in crate::maker) async fn pick_shots(&self) -> Result<()> {
        let answer = self.choose_beat_shots("").await?;
        self.production.change(|video| video.answer = Some(answer).filter(|a| !a.is_empty()));
        Ok(())
    }

    /// Picks (or recuts with `wish`) the shots, framing and voice lines for a beat montage.
    pub(in crate::maker) async fn choose_beat_shots(&self, wish: &str) -> Result<String> {
        let folder = self.production.folder();
        let build = folder.join("build");
        let sources: Vec<BeatSource> = read_json(&build.join("beat-sources.json"))?;
        if sources.is_empty() {
            return Err(Error::Refused("No footage was downloaded. Add a working video link for the montage."));
        }

        // 1. Prepare and analyze the song (user song or built-in mood composition).
        let mut song = self.prepare_beat_song().await?;

        // 2. Detect shots, hear spoken lines, and draw contact sheets (reused on recut).
        let catalog = self.ensure_beat_catalog(&sources).await?;
        let examples = fit_song(&mut song, &catalog.shots)
            .ok_or(Error::Refused("No visible shots fit the music. Add footage with longer, clear scenes."))?;

        // 3. Ask the agent (with read access to the contact sheets folder) to choose chapters, shots & voices.
        self.production.step(if wish.is_empty() { "Choosing shots and voice lines" } else { "Recutting montage" });
        let request = self.full_request().await?;
        let language = self.video().talk_language(self.app_language());
        let previous: Option<TimedMontage> =
            if wish.is_empty() { None } else { read_json(&build.join("beat-plan.json")).ok() };
        let base_prompt = build_pick_prompt(
            &request,
            wish,
            &sources,
            &song,
            &catalog,
            previous.as_ref(),
            self.video().cut_instructions.as_deref(),
            language.name(),
            &examples,
        );

        let sheets_dir = build.join("sheets");
        let mut mistakes_note = String::new();
        let mut last_plan = None;
        let constrained = !examples.is_empty();

        // A constrained plan already includes a working sequence. Allow one correction.
        let attempts = if constrained { 2 } else { 3 };
        for attempt in 0..attempts {
            let prompt = format!("{base_prompt}{mistakes_note}");
            let turn = Turn {
                effort: "medium".into(),
                folder: Some(sheets_dir.clone()),
                patience: Duration::from_secs(360),
                ..Turn::new(self.agent()?)
            };
            let said =
                self.turn(turn, &prompt, None, &takeworks_agent::turn::Inbox::default(), &mut |_| ()).await?.text;
            self.log(&format!("2-beat-pick-{}", attempt + 1), &said);
            let Some(obj) = answer::first_object(&said) else {
                mistakes_note =
                    "\n\nYour last answer was not valid JSON. Return ONLY one JSON object matching the schema.".into();
                continue;
            };
            let mut parsed = selected_shots(&Value::Object(obj))?;
            if constrained {
                // The fitted counts already account for pace. A second slowdown would
                // discard shots after validation and could overrun the remaining ones.
                parsed.pace = Pace::Normal;
            }
            let mistakes = validate_plan(&parsed, &song, &catalog.shots, &sources, &catalog.voices, constrained);
            last_plan = Some((parsed, mistakes.is_empty()));
            if mistakes.is_empty() {
                break;
            }
            mistakes_note = format!(
                "\n\nYour last answer had these mistakes. Fix ALL of them and return the complete JSON:\n- {}",
                mistakes.iter().take(12).cloned().collect::<Vec<_>>().join("\n- ")
            );
        }

        let (mut plan, valid) =
            last_plan.ok_or(Error::Refused("The agent returned an unreadable shot list. Press Try again."))?;
        if !valid {
            sanitize_plan(&mut plan, &catalog.shots, &sources, &examples)?;
        }
        write_json(&build.join("beat-song.json"), &song)?;
        let timed = build_timed_montage(&song, &plan, &catalog.shots, &catalog.voices);
        write_json(&build.join("beat-plan.json"), &timed)?;

        let answer_text = montage_summary(&timed, language.is_english());
        let voice_lines: Vec<String> = timed.voices.iter().map(|v| v.text.clone()).collect();
        self.production.change(|video| {
            video.script = voice_lines;
            if !plan.name.trim().is_empty() {
                video.name = cut_title(&plan.name, 60);
            }
        });
        Ok(answer_text)
    }

    /// Resolves and analyzes the song for the beat montage. Never auto-picks an unnamed user song.
    async fn prepare_beat_song(&self) -> Result<SongWindow> {
        let folder = self.production.folder();
        let build = folder.join("build");
        let idea = self.production.read(|video| video.idea.clone());
        let target = requested_seconds(&idea).map(|s| s as f64).unwrap_or(DEFAULT_BEAT_SECONDS);

        // Check attached song first; then explicitly named library song; never auto-pick an unnamed user song.
        let mut code = self.production.read(|video| video.music.as_ref().and_then(|m| m.code.clone()));
        if code.is_none() {
            let request = self.full_request().await?;
            if let Some(track) = self.with_library(move |library| find_named_track(library, &request)).await? {
                code = Some(track.code.clone());
                self.production.change(|video| {
                    video.music = Some(takeworks_video::MusicChoice { code: Some(track.code), ..Default::default() });
                });
            }
        }

        if let Some(code) = code.filter(|c| !c.is_empty()) {
            self.production.step("Analyzing song beats and drops");
            let folder_for_lib = folder.clone();
            let code_copy = code.clone();
            let track = self
                .with_library(move |library| {
                    let track = library.track(&code_copy)?;
                    if let Some(ref t) = track {
                        library.use_track(&t.code, None, &folder_for_lib)?;
                    }
                    Ok(track)
                })
                .await?;
            if let Some(track) = track {
                let song_file = folder.join("music/song.m4a");
                let map =
                    busy(move |_| analyze_file(&song_file, Clip::default()).map_err(|e| Error::Step(e.to_string())))
                        .await?;
                return Ok(select_song_window(
                    &map,
                    "music/song.m4a".into(),
                    track.credit.unwrap_or(track.name),
                    true,
                    target,
                ));
            }
        }

        // Built-in music in the requested mood, on its exact deterministic tempo and beat grid.
        self.production.step("Composing built-in music on a beat grid");
        let (seed, mood) = self.production.read(|video| {
            let seed = video.score.as_ref().map_or(7, |s| s.seed);
            let mood = video
                .score
                .as_ref()
                .and_then(|s| s.mood.clone())
                .or_else(|| requested_mood(&video.idea).map(str::to_owned));
            (seed, mood)
        });
        let wav = build.join("beat-music.wav");
        let composed = busy(move |stop| {
            compose_track(target + 6.0, seed, mood.as_deref(), &wav, stop).map_err(|e| Error::Step(e.to_string()))
        })
        .await?;
        let sections = composed_sections(&composed);
        let map = BeatMap {
            bpm: composed.bpm,
            steady: true,
            confidence: 1.0,
            phase_confidence: 1.0,
            bar_confidence: 1.0,
            beats: composed.beats,
            bars: Vec::new(),
            accents: Vec::new(),
            sections,
            drops: composed.drops,
        };
        let credit = format!("TakeWorks ({})", composed.mood);
        Ok(select_song_window(&map, "build/beat-music.wav".into(), credit, false, target))
    }

    /// Runs local shot detection, speech recognition, and contact sheet generation (cached on disk).
    async fn ensure_beat_catalog(&self, sources: &[BeatSource]) -> Result<BeatCatalog> {
        let build = self.production.folder().join("build");
        let cache = build.join("beat-catalog.json");
        if cache.is_file()
            && let Ok(existing) = read_json::<BeatCatalog>(&cache)
            && !existing.shots.is_empty()
        {
            return Ok(existing);
        }

        self.production.step("Detecting shots and listening to original voices");
        let recognizer = self.desk.recognizer.clone();
        let sources_owned = sources.to_vec();
        let build_owned = build.clone();

        let catalog = busy(move |stop| build_catalog(&build_owned, &sources_owned, &recognizer, stop)).await?;
        write_json(&cache, &catalog)?;
        Ok(catalog)
    }
}

fn composed_sections(composed: &takeworks_sound::ComposedTrack) -> Vec<Section> {
    let first_drop = composed.drops.first().copied().unwrap_or(composed.beat * 8.0);
    if first_drop > 1.0 && first_drop < composed.duration - 2.0 {
        vec![
            Section { start: 0.0, end: first_drop, kind: SectionKind::Quiet },
            Section { start: first_drop, end: composed.duration, kind: SectionKind::Loud },
        ]
    } else {
        vec![Section { start: 0.0, end: composed.duration, kind: SectionKind::Loud }]
    }
}

/// Local blocking pass: detects shots, runs Whisper/speech recognition, and draws numbered contact sheets.
fn build_catalog(
    build: &Path,
    sources: &[BeatSource],
    recognizer: &takeworks_speech::Recognizer,
    stop: &Stop,
) -> Result<BeatCatalog> {
    let sheets_dir = build.join("sheets");
    let thumbs_dir = build.join("beat-thumbs");
    fs::create_dir_all(&sheets_dir)?;
    fs::create_dir_all(&thumbs_dir)?;

    let face_finder = takeworks_faces::Finder::new().ok();
    let mut all_shots: Vec<BeatShotCandidate> = Vec::new();
    let mut all_voices: Vec<BeatVoiceLine> = Vec::new();
    let mut voice_id = 0usize;

    for source in sources {
        let mut src_shots: Vec<BeatShotCandidate> = Vec::new();
        let lang = source.language.as_deref().filter(|l| !l.is_empty()).unwrap_or("auto");

        for part in &source.parts {
            stop.check()?;
            let part_dir = build.join(&part.folder);
            let video_file = part_dir.join("source.mp4");
            let audio_file = part_dir.join("source.m4a");

            // 1. Extract trimmed audio & run speech recognition.
            if audio_file.is_file() {
                let sound_wav = part_dir.join("sound.wav");
                let heard_wav = part_dir.join("heard.wav");
                let (from, to) = ((part.start - part.offset).max(0.0), (part.end - part.offset).max(0.1));
                let trim_af = format!("atrim={from}:{to},asetpts=PTS-{from}/TB,aresample=48000:async=1:first_pts=0");
                let _ = Run::ffmpeg(arguments!["-copyts", "-i", &audio_file, "-af", trim_af, "-ac", "2", &sound_wav])
                    .patience(Duration::from_secs(600))
                    .wait(stop);
                if sound_wav.is_file() {
                    let _ = Run::ffmpeg(arguments![
                        "-i",
                        &sound_wav,
                        "-ar",
                        "16000",
                        "-ac",
                        "1",
                        "-af",
                        "adelay=300,apad=pad_dur=0.5",
                        &heard_wav
                    ])
                    .patience(Duration::from_secs(300))
                    .wait(stop);
                    if heard_wav.is_file()
                        && let Ok(heard_words) = recognizer.words(&heard_wav, lang, stop)
                    {
                        let mut cut_words: Vec<Word> = heard_words
                            .into_iter()
                            .filter_map(|w| {
                                if plain(&w.text).is_empty() || w.text.starts_with(['[', '(']) {
                                    return None;
                                }
                                let s = (w.start - LEAD).max(0.0);
                                let e = (w.end - LEAD).max(s + 0.06);
                                Some(Word(w.text, part.start + s, part.start + e, 0))
                            })
                            .collect();
                        if let Ok(wav) = Wav::read(&sound_wav) {
                            let loudness = [Loudness::of(&wav.samples, 2)];
                            let cut_parts = [CutPart { start: part.start, end: part.end, offset: part.offset }];
                            settle(&mut cut_words, &cut_parts, &loudness);
                        }
                        let phrases = group_phrases(&cut_words, source.index, part.index, &mut voice_id);
                        all_voices.extend(phrases);
                    }
                }
            }

            // 2. Detect local visual shots.
            if video_file.is_file() {
                let raw_spans = detect_shots(&video_file, part.start, part.end, part.offset, stop);
                for (s, e) in raw_spans {
                    if e - s < MIN_SHOT_SECONDS {
                        continue;
                    }
                    src_shots.push(BeatShotCandidate {
                        id: 0,
                        source: source.index,
                        part: part.index,
                        start: s,
                        end: e,
                        thumb_at: s + (e - s) * 0.35,
                        active_box: ActiveBox::default(),
                        is_black: false,
                        is_title_card: false,
                        is_interview: false,
                    });
                }
            }
        }

        // Spread candidates cleanly if one source has too many.
        if src_shots.len() > MAX_CANDIDATES_PER_SOURCE {
            let total = src_shots.len();
            src_shots = (0..MAX_CANDIDATES_PER_SOURCE)
                .map(|i| src_shots[i * total / MAX_CANDIDATES_PER_SOURCE].clone())
                .collect();
        }
        all_shots.extend(src_shots);
    }

    if all_shots.len() > MAX_TOTAL_CANDIDATES {
        let total = all_shots.len();
        all_shots = (0..MAX_TOTAL_CANDIDATES).map(|i| all_shots[i * total / MAX_TOTAL_CANDIDATES].clone()).collect();
    }

    // 3. Extract thumbnail per candidate, analyze quality flags & active crop box, and build sheets.
    let mut thumb_paths: Vec<(usize, PathBuf)> = Vec::with_capacity(all_shots.len());
    for (idx, shot) in all_shots.iter_mut().enumerate() {
        stop.check()?;
        shot.id = idx + 1;
        let part = &sources[shot.source].parts[shot.part];
        let video_file = build.join(&part.folder).join("source.mp4");
        let seek = (shot.thumb_at - part.offset).max(0.0);
        let thumb_file = thumbs_dir.join(format!("shot-{:03}.jpg", shot.id));
        let _ = Run::ffmpeg(arguments![
            "-ss",
            format!("{seek:.3}"),
            "-i",
            &video_file,
            "-frames:v",
            "1",
            "-vf",
            format!("scale={CELL_W}:{CELL_IMG_H}:force_original_aspect_ratio=decrease,pad={CELL_W}:{CELL_IMG_H}:(ow-iw)/2:(oh-ih)/2:black"),
            "-q:v",
            "4",
            &thumb_file
        ])
        .patience(Duration::from_secs(30))
        .wait(stop);

        if let Ok(img) = image::open(&thumb_file) {
            let rgb = img.to_rgb8();
            let (active, is_black, is_title_card) = inspect_thumbnail(&rgb);
            shot.active_box = active;
            shot.is_black = is_black;
            shot.is_title_card = is_title_card;
            if !is_black
                && !is_title_card
                && let Some(ref finder) = face_finder
                && let Ok(found) = finder.look(&thumb_file, (rgb.width(), rgb.height()), 1, stop)
            {
                let h = f64::from(rgb.height());
                let huge_face = found.iter().flat_map(|(_, boxes)| boxes).any(|b| b[3] >= h * 0.28 && b[2] >= h * 0.20);
                shot.is_interview = huge_face;
            }
        } else {
            shot.is_black = true;
        }
        thumb_paths.push((shot.id, thumb_file));
    }

    let sheets = render_contact_sheets(&sheets_dir, &all_shots, &thumb_paths)?;
    Ok(BeatCatalog { shots: all_shots, voices: all_voices, sheets })
}

/// Groups word-level recognizer timestamps into clean spoken phrases.
fn group_phrases(words: &[Word], source: usize, part: usize, next_id: &mut usize) -> Vec<BeatVoiceLine> {
    let mut lines: Vec<BeatVoiceLine> = Vec::new();
    let mut current: Vec<&Word> = Vec::new();

    let flush = |buf: &mut Vec<&Word>, out: &mut Vec<BeatVoiceLine>, next_id: &mut usize| {
        if buf.len() < 2 {
            buf.clear();
            return;
        }
        let start = buf[0].1;
        let end = buf[buf.len() - 1].2;
        if end - start < 0.45 {
            buf.clear();
            return;
        }
        *next_id += 1;
        let text = buf.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
        let recognized: Vec<RecognizedWord> =
            buf.iter().map(|w| RecognizedWord { text: w.0.clone(), start: w.1, end: w.2 }).collect();
        out.push(BeatVoiceLine { id: *next_id, source, part, start, end, text, words: recognized });
        buf.clear();
    };

    for word in words {
        let gap = current.last().map_or(0.0, |prev| word.1 - prev.2);
        let span = current.first().map_or(0.0, |first| word.2 - first.1);
        let ends_sentence = current.last().is_some_and(|prev| prev.0.ends_with(['.', '?', '!']));
        if !current.is_empty() && (gap >= 0.7 || span >= 6.5 || current.len() >= 14 || ends_sentence) {
            flush(&mut current, &mut lines, next_id);
        }
        current.push(word);
    }
    flush(&mut current, &mut lines, next_id);
    lines
}

/// Runs ffmpeg scene-score detection locally and subdivides long continuous shots into sub-candidates.
fn detect_shots(video: &Path, part_start: f64, part_end: f64, offset: f64, stop: &Stop) -> Vec<(f64, f64)> {
    let from = (part_start - offset).max(0.0);
    let len = (part_end - part_start).max(1.0);
    let vf = "fps=8,scale=240:-2,select='gt(scene,0.22)',metadata=print:key=lavfi.scene_score:file=-";
    let words = arguments![
        "-ss",
        format!("{from:.3}"),
        "-t",
        format!("{len:.3}"),
        "-i",
        video,
        "-vf",
        vf,
        "-an",
        "-f",
        "null",
        "-"
    ];
    let mut cuts: Vec<f64> = Vec::new();
    if let Ok(printed) = Run::ffmpeg(words).patience(Duration::from_secs(180)).wait(stop) {
        let text = String::from_utf8_lossy(&printed.output);
        for token in text.split_whitespace() {
            if let Some(val) = token.strip_prefix("pts_time:")
                && let Ok(rel) = val.parse::<f64>()
            {
                cuts.push(part_start + rel);
            }
        }
    }
    spans_between(&cuts, part_start, part_end)
}

/// The pieces between the cuts that are long enough to use, none with a cut inside.
fn spans_between(cuts: &[f64], from: f64, to: f64) -> Vec<(f64, f64)> {
    let starts = std::iter::once(from).chain(cuts.iter().map(|cut| cut + CUT_MARGIN));
    let ends = cuts.iter().map(|cut| cut - CUT_MARGIN).chain(std::iter::once(to));
    let mut out = Vec::new();
    for (mut a, b) in starts.zip(ends) {
        while b - a > MAX_SUBSHOT_SECONDS * 1.4 {
            out.push((a, a + MAX_SUBSHOT_SECONDS));
            a += MAX_SUBSHOT_SECONDS;
        }
        if b - a >= MIN_SHOT_SECONDS {
            out.push((a, b));
        }
    }
    out
}

/// Inspects a candidate thumbnail for black borders (`ActiveBox`), black/blank frames, and flat title cards.
fn inspect_thumbnail(rgb: &RgbImage) -> (ActiveBox, bool, bool) {
    let (w, h) = (rgb.width() as usize, rgb.height() as usize);
    if w == 0 || h == 0 {
        return (ActiveBox::default(), true, false);
    }
    let px = |x: usize, y: usize| rgb.get_pixel(x as u32, y as u32).0;
    let is_black = |p: [u8; 3]| p[0] <= BLACK_PX && p[1] <= BLACK_PX && p[2] <= BLACK_PX;

    let row_black = |y: usize| (0..w).filter(|&x| is_black(px(x, y))).count() as f64 / w as f64 >= 0.92;
    let mut y0 = 0;
    while y0 < h && row_black(y0) {
        y0 += 1;
    }
    let mut y1 = h;
    while y1 > y0 && row_black(y1 - 1) {
        y1 -= 1;
    }
    if y1.saturating_sub(y0) < h / 5 {
        return (ActiveBox::default(), true, false);
    }
    let col_black = |x: usize| (y0..y1).filter(|&y| is_black(px(x, y))).count() as f64 / (y1 - y0) as f64 >= 0.92;
    let mut x0 = 0;
    while x0 < w && col_black(x0) {
        x0 += 1;
    }
    let mut x1 = w;
    while x1 > x0 && col_black(x1 - 1) {
        x1 -= 1;
    }
    if x1.saturating_sub(x0) < w / 5 {
        return (ActiveBox::default(), true, false);
    }

    let active = ActiveBox {
        x0: x0 as f64 / w as f64,
        y0: y0 as f64 / h as f64,
        x1: x1 as f64 / w as f64,
        y1: y1 as f64 / h as f64,
    };

    // Measure brightness, contrast, and flat-background share inside the active area.
    let mut sum = 0.0;
    let mut sum_sq = 0.0;
    let mut n = 0usize;
    let mut rs = Vec::new();
    let mut gs = Vec::new();
    let mut bs = Vec::new();
    for y in (y0..y1).step_by(2) {
        for x in (x0..x1).step_by(2) {
            let [r, g, b] = px(x, y);
            let luma = 0.299 * f64::from(r) + 0.587 * f64::from(g) + 0.114 * f64::from(b);
            sum += luma;
            sum_sq += luma * luma;
            n += 1;
            rs.push(r);
            gs.push(g);
            bs.push(b);
        }
    }
    let mean = sum / n.max(1) as f64;
    let var = (sum_sq / n.max(1) as f64 - mean * mean).max(0.0);
    let std = var.sqrt();
    let blank = mean < 15.0 || std < 8.5;

    rs.sort_unstable();
    gs.sort_unstable();
    bs.sort_unstable();
    let mid = [rs[rs.len() / 2], gs[gs.len() / 2], bs[bs.len() / 2]];
    let near_bg = rs
        .iter()
        .zip(&gs)
        .zip(&bs)
        .filter(|&((&r, &g), &b)| r.abs_diff(mid[0]) <= 14 && g.abs_diff(mid[1]) <= 14 && b.abs_diff(mid[2]) <= 14)
        .count();
    let flat_share = near_bg as f64 / n.max(1) as f64;
    let is_title_card = !blank && flat_share >= 0.86;
    (active, blank, is_title_card)
}

/// Renders numbered JPEG contact sheets (`sheet-01.jpg`, ...) with crisp `#ID  S1 0:42` labels.
fn render_contact_sheets(
    sheets_dir: &Path,
    shots: &[BeatShotCandidate],
    thumbs: &[(usize, PathBuf)],
) -> Result<Vec<String>> {
    // Remove old sheets before regenerating.
    if let Ok(entries) = fs::read_dir(sheets_dir) {
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("sheet-") {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
    let mut names = Vec::new();
    for (page, chunk) in shots.chunks(CELLS_PER_SHEET).enumerate() {
        let rows = (chunk.len() as u32).div_ceil(SHEET_COLS);
        let mut sheet = RgbImage::from_pixel(SHEET_COLS * CELL_W, rows * CELL_H, Rgb([16, 16, 18]));
        for (i, shot) in chunk.iter().enumerate() {
            let col = (i as u32) % SHEET_COLS;
            let row = (i as u32) / SHEET_COLS;
            let ox = col * CELL_W;
            let oy = row * CELL_H;
            if let Some((_, path)) = thumbs.iter().find(|(id, _)| *id == shot.id)
                && let Ok(img) = image::open(path)
            {
                let rgb = img.to_rgb8();
                for y in 0..rgb.height().min(CELL_IMG_H) {
                    for x in 0..rgb.width().min(CELL_W) {
                        sheet.put_pixel(ox + x, oy + CELL_BAR_H + y, *rgb.get_pixel(x, y));
                    }
                }
            }
            let badge = format!(
                "#{} S{} {} ({:.1}s){}",
                shot.id,
                shot.source + 1,
                clock(shot.start),
                shot.duration(),
                if shot.is_black {
                    " [BLK]"
                } else if shot.is_title_card {
                    " [TXT]"
                } else if shot.is_interview {
                    " [INT]"
                } else {
                    ""
                }
            );
            draw_label(&mut sheet, ox + 8, oy + 9, &badge, Rgb([250, 250, 245]));
        }
        let name = format!("sheet-{:02}.jpg", page + 1);
        sheet.save(sheets_dir.join(&name)).map_err(|e| std::io::Error::other(e.to_string()))?;
        names.push(name);
    }
    Ok(names)
}

/// Minimal crisp 5x7 uppercase/digit bitmap font for burning shot numbers onto contact sheets.
fn draw_label(img: &mut RgbImage, mut x: u32, y: u32, text: &str, color: Rgb<u8>) {
    let scale = 2u32;
    for ch in text.chars() {
        let rows = glyph(ch.to_ascii_uppercase());
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5u32 {
                if (bits >> (4 - rx)) & 1 == 1 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = x + rx * scale + dx;
                            let py = y + (ry as u32) * scale + dy;
                            if px < img.width() && py < img.height() {
                                img.put_pixel(px, py, color);
                            }
                        }
                    }
                }
            }
        }
        x += 6 * scale;
        if x + 12 >= img.width() {
            break;
        }
    }
}

fn glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x06, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '#' => [0x0A, 0x0A, 0x1F, 0x0A, 0x1F, 0x0A, 0x0A],
        ':' => [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x04],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        _ => [0x00; 7],
    }
}

#[allow(clippy::too_many_arguments)]
fn build_pick_prompt(
    request: &str,
    wish: &str,
    sources: &[BeatSource],
    song: &SongWindow,
    catalog: &BeatCatalog,
    previous: Option<&TimedMontage>,
    cut_instructions: Option<&str>,
    language: &str,
    examples: &[Vec<usize>],
) -> String {
    let mut source_list = String::new();
    for s in sources {
        let _ = writeln!(source_list, "- S{}: \"{}\" by {} ({})", s.index + 1, s.title, s.channel, clock(s.duration));
    }

    let mut chapter_list = String::new();
    for ch in &song.chapters {
        let kind = match ch.kind {
            SectionKind::Quiet => "QUIET (slower cuts)",
            SectionKind::Loud => "LOUD (faster cuts)",
        };
        let drop = if ch.starts_on_drop { " [OPENS ON DROP]" } else { "" };
        let _ = writeln!(
            chapter_list,
            "- Chapter {}: {kind}{drop}, {:.2}s to {:.2}s ({} beats) -> pick ~{} shots",
            ch.index + 1,
            ch.start_sec,
            ch.end_sec,
            ch.end_beat - ch.start_beat,
            ch.target_shots
        );
    }

    if !examples.is_empty() {
        let _ = writeln!(
            chapter_list,
            "Limited footage: use the listed counts. IDs that fit in order, grouped by chapter: {examples:?}. Check visually before using them."
        );
    }

    let allow_flagged = BeatShotCandidate::allow_flagged(&catalog.shots);
    let shot_rule = if allow_flagged {
        "The title and interview flags are estimates. Use the best visible shots even if flagged. Never pick black or blank frames."
    } else {
        "NEVER pick title cards, credits, text slates, channel logos, black/blank frames, or talking-head interviews."
    };
    let mut shot_list = String::new();
    for s in &catalog.shots {
        if !s.usable(allow_flagged) {
            continue;
        }
        let _ = writeln!(
            shot_list,
            "#{}: S{} P{} {:.1}s-{:.1}s ({:.1}s)",
            s.id,
            s.source + 1,
            s.part,
            s.start,
            s.end,
            s.duration()
        );
    }

    let mut voice_list = String::new();
    for s in sources {
        let src_voices: Vec<_> = catalog.voices.iter().filter(|v| v.source == s.index).collect();
        if src_voices.is_empty() {
            continue;
        }
        let _ = writeln!(voice_list, "From S{} (\"{}\"):", s.index + 1, s.title);
        // Keep up to 70 lines per source (never letting an early documentary starve later radio sources).
        let shown: Vec<_> = if src_voices.len() <= 70 {
            src_voices
        } else {
            let total = src_voices.len();
            (0..70).map(|i| src_voices[i * total / 70]).collect()
        };
        for v in shown {
            let _ = writeln!(
                voice_list,
                "  - V{} [source:{}, part:{}, {:.2}s-{:.2}s]: \"{}\"",
                v.id, v.source, v.part, v.start, v.end, v.text
            );
        }
    }
    if voice_list.is_empty() {
        voice_list = "(No spoken lines recognized in the downloaded footage.)\n".into();
    }

    let pace_rule = if examples.is_empty() {
        r#"Set `"pace"` to `"normal"`, `"slower"` (if they asked for slower cuts), or `"faster"` (if they asked for faster cuts)."#
    } else {
        "Use normal pace because the counts are already fitted to the available footage."
    };
    let sheets = catalog.sheets.join(", ");
    let recut_block = if let Some(prev) = previous.filter(|_| !wish.is_empty()) {
        format!(
            "\nCURRENT MONTAGE PLAN (JSON):\n{}\nThe person watched it and says:\n<message>{wish}</message>\nChange EXACTLY what they asked (for example slower/faster pace, dropping or swapping a shot, or changing a voice line) and keep the rest.\n",
            serde_json::to_string_pretty(&prev.plan).unwrap_or_default()
        )
    } else if let Some(extra) = cut_instructions.filter(|e| !e.is_empty()) {
        format!("\nExtra instructions: {extra}\n")
    } else {
        String::new()
    };

    format!(
        r#"You are editing a beat-synced video montage from real footage and original voices.
<request>{request}</request>{recut_block}

CONTACT SHEETS IN THIS FOLDER: {sheets}
IMPORTANT: Open and visually inspect EVERY contact sheet image ({sheets}) before choosing shots!
- {shot_rule}
- Pick vivid, authentic action footage in chronological story order, with NO shot ID reused twice.

SOURCES:
{source_list}
SONG: "{song_name}" ({bpm:.1} BPM, window {win_len:.1}s). The app computes all exact cut timings on whole beats; you only choose the chapters, ordered shots, framing, and 1-2 short voice lines per chapter.
SONG CHAPTERS:
{chapter_list}
CANDIDATE SHOTS (each #ID matches the contact sheets; verify visually on the sheets):
{shot_list}
RECOGNIZED SPOKEN LINES (voice lines may come from ANY source, even a different source than the picture!):
{voice_list}
RULES:
1. Return one chapter per song chapter (matching the song drops and story arc from start to finish).
2. Inside each chapter, return roughly the requested number of shots in story order (avoid repeating visually identical consecutive frames). Each shot has `id` (from the contact sheets) and `focus_x` (0.0 left, 0.5 center, 1.0 right) so vertical framing centers on the subject. Avoid shots with burnt-in text banners covering the bottom, especially on the final shot.
3. When available, aim for ONE short, iconic original radio/video voice line in EVERY chapter (about 3 to 5 voice lines total across the montage, at most 2 per chapter). Prefer authentic mission/radio calls (e.g., countdown, liftoff, go for staging/orbit, go for landing, Eagle has landed) over documentary narrator exposition. Copy exact `source`, `part`, `start`, `end` whole-phrase timestamps from RECOGNIZED SPOKEN LINES — never cut mid-word and never invent narrator lines. Noisy radio audio can cause speech recognition typos (for example "we have a liftoff" misheard as "we have enough time"): keep the exact timestamps and either fix obvious misheard words in `text` when sure from context, or skip garbled/repetitive lines.
4. If a countdown or dramatic line should land its key word on a drop (for example `"zero"` landing right on liftoff drop), set `"anchor_word": "zero"` and `"anchor_at": "drop"`.
5. {pace_rule}
6. Write the title and chapter names in {language}. Use only descriptive names, no explanations or validation notes.

Return ONLY one JSON object:
{{"name": "short title under 48 chars", "pace": "normal", "show_captions": true, "caption_size": 1.0, "chapters": [{{"name": "Chapter name", "shots": [{{"id": 1, "focus_x": 0.5}}], "voices": [{{"source": 0, "part": 0, "start": 11.72, "end": 15.30, "text": "Three, two, one, zero", "anchor_word": "zero", "anchor_at": "drop"}}]}}]}}"#,
        song_name = song.credit_name,
        bpm = song.bpm,
        win_len = song.beats.last().copied().unwrap_or(song.start) - song.start,
    )
}

/// Leniently parses an agent JSON object into `BeatPlan`.
fn parse_beat_plan(value: &Value) -> BeatPlan {
    let name = value["name"].as_str().unwrap_or("Montage").trim().to_owned();
    let pace = match value["pace"].as_str().unwrap_or("normal").to_lowercase().as_str() {
        "slower" | "slow" => Pace::Slower,
        "faster" | "fast" => Pace::Faster,
        _ => Pace::Normal,
    };
    let show_captions = value["show_captions"].as_bool().unwrap_or(true);
    let caption_size = value["caption_size"].as_f64().unwrap_or(1.0).clamp(0.7, 1.5);

    let mut chapters = Vec::new();
    for ch in value["chapters"].as_array().into_iter().flatten() {
        let ch_name = ch["name"].as_str().unwrap_or("Chapter").trim().to_owned();
        let shots: Vec<ChosenShot> = ch["shots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| {
                let id = s["id"].as_u64().or_else(|| s.as_u64())? as usize;
                let focus_x = s["focus_x"].as_f64().unwrap_or(0.5).clamp(0.0, 1.0);
                let offset = s["offset"].as_f64().unwrap_or(0.0).max(0.0);
                Some(ChosenShot { id, focus_x, offset })
            })
            .collect();
        let voices: Vec<ChosenVoice> = ch["voices"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let source = v["source"].as_u64()? as usize;
                let part = v["part"].as_u64().unwrap_or(0) as usize;
                let start = v["start"].as_f64()?;
                let end = v["end"].as_f64()?;
                let text = v["text"].as_str()?.trim().to_owned();
                if text.is_empty() || end <= start {
                    return None;
                }
                let anchor_word = v["anchor_word"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                let anchor_at = v["anchor_at"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
                let anchor_time = v["anchor_time"].as_f64();
                Some(ChosenVoice { source, part, start, end, text, anchor_word, anchor_at, anchor_time })
            })
            .take(2)
            .collect();
        chapters.push(BeatChapter { name: ch_name, shots, voices });
    }
    BeatPlan { name, pace, show_captions, caption_size, chapters }
}

/// Empty selections can mean the request was not for a montage. Never invent picks.
fn selected_shots(value: &Value) -> Result<BeatPlan> {
    let plan = parse_beat_plan(value);
    if plan.chapters.iter().all(|ch| ch.shots.is_empty()) {
        return Err(Error::Refused(
            "The agent selected no shots. If you want a montage, say which moments to include or add another clip.",
        ));
    }
    Ok(plan)
}

/// Recover a nonempty draft after the correction budget is spent. For scarce
/// footage only the fitted sequence is known to cover the whole window.
fn sanitize_plan(
    plan: &mut BeatPlan,
    candidates: &[BeatShotCandidate],
    sources: &[BeatSource],
    fitted: &[Vec<usize>],
) -> Result<()> {
    if !fitted.is_empty() {
        plan.chapters = fitted
            .iter()
            .enumerate()
            .map(|(index, ids)| {
                let name = plan
                    .chapters
                    .get(index)
                    .map(|ch| ch.name.clone())
                    .unwrap_or_else(|| format!("Chapter {}", index + 1));
                let shots = ids.iter().map(|&id| ChosenShot { id, focus_x: 0.5, offset: 0.0 }).collect();
                BeatChapter { name, shots, voices: Vec::new() }
            })
            .collect();
        return Ok(());
    }
    let mut seen = std::collections::BTreeSet::new();
    for ch in &mut plan.chapters {
        ch.shots.retain(|s| candidates.iter().any(|c| c.id == s.id && c.usable(true)) && seen.insert(s.id));
        // Rendering indexes the downloaded parts directly. Timing resolves overlaps.
        ch.voices.retain(|v| {
            sources
                .get(v.source)
                .and_then(|s| s.parts.get(v.part))
                .is_some_and(|part| v.start >= part.start && v.end <= part.end)
        });
    }
    plan.chapters.retain(|ch| !ch.shots.is_empty());
    if plan.chapters.is_empty() {
        return Err(Error::Refused(
            "None of the selected shots are visible in the footage. Choose other moments or add another clip.",
        ));
    }
    Ok(())
}

/// Describe only what survived timing, never the agent's draft or validation feedback.
fn montage_summary(timed: &TimedMontage, english: bool) -> String {
    let seconds = timed.total_duration;
    let count = timed.shots.len();
    if english {
        let noun = if count == 1 { "shot" } else { "shots" };
        format!("The montage runs {seconds:.1} seconds and uses {count} {noun}.")
    } else {
        format!("Video dài {seconds:.1} giây, gồm {count} cảnh.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ample_fallback_keeps_only_distinct_visible_shots_and_safe_voice_references() {
        let shot = |id, is_black| BeatShotCandidate {
            id,
            source: 0,
            part: 0,
            start: 0.0,
            end: 5.0,
            thumb_at: 2.0,
            active_box: ActiveBox::default(),
            is_black,
            is_title_card: false,
            is_interview: false,
        };
        let mut shots = [shot(1, false), shot(2, true)];
        let reply = serde_json::json!({"chapters":[
            {"shots":[99,2]},
            {"name":"Keep","shots":[1,1],"voices":[{"source":8,"start":0,"end":2,"text":"Bad source"}]},
            {"shots":[1]}
        ]});
        let mut plan = selected_shots(&reply).unwrap();
        sanitize_plan(&mut plan, &shots, &[], &[]).unwrap();
        assert_eq!(plan.chapters.len(), 1);
        assert_eq!(plan.chapters[0].name, "Keep");
        assert_eq!(plan.chapters[0].shots.len(), 1);
        assert_eq!(plan.chapters[0].shots[0].id, 1);
        assert!(plan.chapters[0].voices.is_empty());

        shots[0].is_black = true;
        assert!(sanitize_plan(&mut plan, &shots, &[], &[]).is_err());
    }

    #[test]
    fn empty_agent_selection_stops_without_retry_or_inventing_shots() {
        let reply = serde_json::json!({"chapters":[{"shots":[]}], "answer":"pick at least 17 shots"});
        let error = selected_shots(&reply).unwrap_err().to_string();
        assert!(error.contains("selected no shots") && error.contains("which moments"));
        assert!(!error.contains("Try again") && !error.contains("17"));
    }

    #[test]
    fn agent_commentary_is_not_part_of_the_saved_plan() {
        let reply = serde_json::json!({"chapters":[{"shots":[1]}], "answer":"No montage. Pick at least 17 shots."});
        let plan = selected_shots(&reply).unwrap();
        assert!(!serde_json::to_string(&plan).unwrap().contains("17 shots"));
    }

    #[test]
    fn no_shot_touches_a_cut_of_the_original() {
        let spans = spans_between(&[4.0, 4.5, 8.0, 15.5], 0.0, 16.0);
        let expected = [(0.0, 3.9), (4.6, 7.9), (8.1, 13.1), (13.1, 15.4)];
        assert_eq!(spans.len(), expected.len(), "{spans:?}");
        for (found, wanted) in spans.iter().zip(expected) {
            assert!((found.0 - wanted.0).abs() < 1e-9 && (found.1 - wanted.1).abs() < 1e-9, "{spans:?}");
        }
        assert_eq!(spans_between(&[], 2.0, 5.0), [(2.0, 5.0)]);
    }
}
