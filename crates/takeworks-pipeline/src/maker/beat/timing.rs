//! Deterministic beat timing, song window selection, voice placement, and validation for beat montages.

use std::collections::BTreeSet;

use takeworks_beat::{BeatMap, Section, SectionKind};

use super::{
    BEAT_FPS, BeatPlan, BeatShotCandidate, BeatSource, BeatVoiceLine, ChosenVoice, Pace, PlacedVoice, SongChapter,
    SongWindow, TimedChapter, TimedMontage, TimedShot,
};

/// Extra frames held on the final hero shot for a clean ending fade-out (1.2 seconds at 30 fps).
const END_HOLD_FRAMES: usize = 36;
/// Minimum silence gap between two placed voice lines, in seconds.
const MIN_VOICE_GAP: f64 = 0.25;
/// Shortest allowed voice line clip, in seconds.
const MIN_VOICE_DURATION: f64 = 0.45;
/// Longest allowed single voice line clip, in seconds.
const MAX_VOICE_DURATION: f64 = 8.5;
/// Lead beats before a drop when opening a montage on a quiet build-up.
const DROP_LEAD_BEATS: usize = 8;
/// Beats in one standard 4-bar phrase when splitting long sections into chapters.
const PHRASE_BEATS: usize = 16;
/// Tolerance when checking if a candidate shot is long enough for its beat slot.
const DURATION_TOLERANCE: f64 = 0.08;
/// Maximum allowed backwards jump inside one source across consecutive chapters before flagging order.
const BACKWARD_ORDER_SLACK: f64 = 8.0;

/// Picks the best window of an analyzed song around `target_seconds`, anchoring chapters on drops.
pub(super) fn select_song_window(
    map: &BeatMap,
    audio_rel: String,
    credit_name: String,
    is_user_song: bool,
    target_seconds: f64,
) -> SongWindow {
    let target = target_seconds.clamp(12.0, 90.0);
    let beats = usable_beats(map);
    if beats.len() < 4 {
        let bpm = if map.bpm > 40.0 { map.bpm } else { 110.0 };
        let step = 60.0 / bpm;
        let count = (target / step).round().max(8.0) as usize;
        let synthetic: Vec<f64> = (0..=count).map(|i| i as f64 * step).collect();
        let chapters = build_chapters(&synthetic, &map.sections, &map.drops);
        return SongWindow { audio_rel, credit_name, is_user_song, bpm, start: 0.0, beats: synthetic, chapters };
    }

    let total_song_end = *beats.last().unwrap_or(&0.0);
    let start_idx = pick_window_start(&beats, &map.drops, target, total_song_end);
    let start_time = beats[start_idx];
    let mut end_idx = start_idx + 1;
    while end_idx + 1 < beats.len() && beats[end_idx] - start_time < target - 0.15 {
        end_idx += 1;
    }
    // Snap total span to a musical multiple of 4 beats when available.
    let span = end_idx - start_idx;
    let rounded_span = ((span as f64 / 4.0).round() as usize * 4).max(8);
    if start_idx + rounded_span < beats.len() && (beats[start_idx + rounded_span] - start_time - target).abs() <= 3.5 {
        end_idx = start_idx + rounded_span;
    }
    let window_beats = beats[start_idx..=end_idx].to_vec();
    let chapters = build_chapters(&window_beats, &map.sections, &map.drops);
    SongWindow { audio_rel, credit_name, is_user_song, bpm: map.bpm, start: start_time, beats: window_beats, chapters }
}

/// Returns a steady beat sequence from `BeatMap`, synthesizing from accents/BPM when unsteady.
fn usable_beats(map: &BeatMap) -> Vec<f64> {
    if map.beats.len() >= 8 {
        return map.beats.clone();
    }
    let bpm = if (55.0..=200.0).contains(&map.bpm) { map.bpm } else { 112.0 };
    let step = 60.0 / bpm;
    let start = map.accents.first().map_or(0.0, |a| a.time);
    let end = map.sections.last().map(|s| s.end).or_else(|| map.accents.last().map(|a| a.time + 4.0)).unwrap_or(60.0);
    let mut out = Vec::new();
    let mut t = start;
    while t <= end + 1e-6 {
        out.push(t);
        t += step;
    }
    out
}

/// Chooses the beat index where the montage window starts, preferring `DROP_LEAD_BEATS` before a strong drop.
fn pick_window_start(beats: &[f64], drops: &[f64], target: f64, song_end: f64) -> usize {
    let mut best: Option<(usize, f64)> = None;
    for &drop in drops {
        let drop_idx = nearest_beat(beats, drop);
        let start_idx = drop_idx.saturating_sub(DROP_LEAD_BEATS);
        let available = song_end - beats[start_idx];
        if available < target * 0.78 {
            continue;
        }
        // Prefer drops that have a clean 8-beat lead-in and plenty of song remaining (and more drops inside).
        let lead = drop_idx - start_idx;
        let drops_inside =
            drops.iter().filter(|&&d| d >= beats[start_idx] + 1.0 && d <= beats[start_idx] + target - 2.0).count();
        let score = (drops_inside as f64) * 3.0
            + if lead == DROP_LEAD_BEATS { 2.0 } else { 0.5 }
            + if drop >= 15.0 { 1.0 } else { 0.0 };
        if best.is_none_or(|(_, prev)| score > prev) {
            best = Some((start_idx, score));
        }
    }
    best.map_or(0, |(idx, _)| idx)
}

/// Index of the beat in `beats` closest to `time`.
pub(super) fn nearest_beat(beats: &[f64], time: f64) -> usize {
    beats
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| (**a - time).abs().total_cmp(&(**b - time).abs()))
        .map_or(0, |(i, _)| i)
}

/// Partitions `window_beats` into musical chapters anchored on drops and section transitions.
fn build_chapters(window_beats: &[f64], sections: &[Section], drops: &[f64]) -> Vec<SongChapter> {
    let total_beats = window_beats.len().saturating_sub(1);
    if total_beats == 0 {
        return Vec::new();
    }
    let t0 = window_beats[0];
    let t_end = window_beats[total_beats];

    // Collect interior beat boundaries: real drops first (spaced >= 12 beats apart), then major section changes.
    let mut drop_beats: BTreeSet<usize> = BTreeSet::new();
    for &drop in drops {
        if drop > t0 + 1.0 && drop < t_end - 3.0 {
            let idx = nearest_beat(window_beats, drop);
            let far_enough = drop_beats.iter().all(|&b| b.abs_diff(idx) >= 12);
            if idx >= 4 && idx + 8 <= total_beats && far_enough {
                drop_beats.insert(idx);
            }
        }
    }
    let mut boundaries: BTreeSet<usize> = BTreeSet::from([0, total_beats]);
    boundaries.extend(drop_beats.iter().copied());
    for section in sections {
        if section.start > t0 + 2.0 && section.start < t_end - 4.0 {
            let idx = nearest_beat(window_beats, section.start);
            if idx >= 8 && idx + 8 <= total_beats && boundaries.iter().all(|&b| b.abs_diff(idx) >= 12) {
                boundaries.insert(idx);
            }
        }
    }

    // Split long chapters (> 20 beats) on 4-bar (16-beat) phrase boundaries so a ~35s montage has 4-5 strong chapters.
    let mut split: Vec<usize> = boundaries.into_iter().collect();
    let mut expanded = vec![split[0]];
    for pair in split.windows(2) {
        let (mut a, b) = (pair[0], pair[1]);
        while b - a > PHRASE_BEATS + 4 {
            let step = if b - a >= PHRASE_BEATS * 2 { PHRASE_BEATS } else { ((b - a) / 2 / 4).max(2) * 4 };
            a += step;
            expanded.push(a);
        }
        expanded.push(b);
    }
    // Merge a tiny trailing chapter (< 8 beats) into its predecessor.
    if expanded.len() >= 3 {
        let last = expanded.len() - 1;
        if expanded[last] - expanded[last - 1] < 8 {
            expanded.remove(last - 1);
        }
    }
    split = expanded;

    // Ensure at least 3 chapters when the window is >= 24 beats long.
    if split.len() < 4 && total_beats >= 24 {
        let desired = if total_beats >= 48 { 4 } else { 3 };
        let mut even = vec![0];
        for i in 1..desired {
            let idx = ((total_beats * i / desired) / 4).max(1) * 4;
            if idx > *even.last().unwrap() + 3 && idx + 3 < total_beats {
                even.push(idx);
            }
        }
        even.push(total_beats);
        split = even;
    }

    let kind_at = |mid_time: f64, starts_on_drop: bool| -> SectionKind {
        if starts_on_drop {
            return SectionKind::Loud;
        }
        sections.iter().find(|s| mid_time >= s.start && mid_time <= s.end).map_or(SectionKind::Loud, |s| s.kind)
    };

    let mut chapters = Vec::new();
    for (index, pair) in split.windows(2).enumerate() {
        let (start_beat, end_beat) = (pair[0], pair[1]);
        let beat_count = end_beat - start_beat;
        let mid_time = (window_beats[start_beat] + window_beats[end_beat]) / 2.0;
        let starts_on_drop = drop_beats.contains(&start_beat) || (index > 0 && drop_beats.is_empty());
        let kind = if index == 0 && drop_beats.contains(&end_beat) {
            SectionKind::Quiet
        } else {
            kind_at(mid_time, starts_on_drop)
        };
        let beats_per_shot = match kind {
            SectionKind::Quiet => 2.0,
            SectionKind::Loud => 1.5,
        };
        let target_shots = ((beat_count as f64 / beats_per_shot).round() as usize).clamp(3.min(beat_count), beat_count);
        chapters.push(SongChapter {
            index,
            kind,
            start_beat,
            end_beat,
            starts_on_drop,
            start_sec: window_beats[start_beat] - t0,
            end_sec: window_beats[end_beat] - t0,
            target_shots,
        });
    }
    chapters
}

/// Computes whole-beat spans for `shot_count` shots filling `total_beats`, faster in loud sections and slower in quiet.
pub(super) fn distribute_beats(total_beats: usize, shot_count: usize, kind: SectionKind, pace: Pace) -> Vec<usize> {
    if shot_count == 0 || total_beats == 0 {
        return Vec::new();
    }
    let count = shot_count.min(total_beats);
    let preferred_base = match (kind, pace) {
        (SectionKind::Quiet, Pace::Slower) => 4,
        (SectionKind::Quiet, Pace::Normal) => 2,
        (SectionKind::Quiet, Pace::Faster) => 2,
        (SectionKind::Loud, Pace::Slower) => 3,
        (SectionKind::Loud, Pace::Normal) => 1,
        (SectionKind::Loud, Pace::Faster) => 1,
    };
    let mut spans = vec![1usize; count];
    let mut used = count;
    // First bring every shot up toward the preferred base (from the end of the chapter forward so hero shots linger).
    for target in 2..=preferred_base {
        for span in spans.iter_mut().rev() {
            if used >= total_beats {
                break;
            }
            if *span < target {
                *span += 1;
                used += 1;
            }
        }
    }
    // Distribute any remaining beats cleanly, favoring the end of the chapter for rhythmic resolution.
    while used < total_beats {
        for span in spans.iter_mut().rev() {
            if used >= total_beats {
                break;
            }
            *span += 1;
            used += 1;
        }
    }
    spans
}

/// Computes exact 30 fps frame timings for every shot and non-overlapping timestamps for every voice line.
pub(super) fn build_timed_montage(
    song: &SongWindow,
    plan: &BeatPlan,
    candidates: &[BeatShotCandidate],
    recognized_voices: &[BeatVoiceLine],
) -> TimedMontage {
    let beats = &song.beats;
    let t0 = song.start;
    let frame_of = |beat_idx: usize| -> usize { ((beats[beat_idx] - t0) * BEAT_FPS).round().max(0.0) as usize };

    // Pair plan chapters with song chapters (if counts differ, partition song chapters proportionally).
    let song_chapters = align_chapters(song, plan.chapters.len());
    let mut timed_shots: Vec<TimedShot> = Vec::new();
    let mut timed_chapters: Vec<TimedChapter> = Vec::new();
    let mut voice_requests: Vec<(usize, &ChosenVoice)> = Vec::new();

    for (ch_idx, (ch, sch)) in plan.chapters.iter().zip(&song_chapters).enumerate() {
        let total_beats = sch.end_beat.saturating_sub(sch.start_beat);
        let usable_shots: Vec<_> = ch
            .shots
            .iter()
            .filter_map(|chosen| candidates.iter().find(|c| c.id == chosen.id).map(|cand| (chosen, cand)))
            .collect();
        if usable_shots.is_empty() || total_beats == 0 {
            continue;
        }
        // Adjust shot count for slower/faster pace while keeping at least 1 shot per chapter.
        let max_shots = match (sch.kind, plan.pace) {
            (SectionKind::Quiet, Pace::Slower) => (total_beats / 3).max(1),
            (SectionKind::Loud, Pace::Slower) => (total_beats / 2).max(1),
            (_, Pace::Normal | Pace::Faster) => total_beats,
        };
        let kept = &usable_shots[..usable_shots.len().min(max_shots)];
        let spans = distribute_beats(total_beats, kept.len(), sch.kind, plan.pace);
        let mut cursor = sch.start_beat;
        let chapter_start_frame = frame_of(sch.start_beat);
        let chapter_end_frame = frame_of(sch.end_beat);

        for (i, ((chosen, cand), &beat_span)) in kept.iter().zip(&spans).enumerate() {
            let start_beat = cursor;
            let end_beat = (cursor + beat_span).min(beats.len() - 1);
            let start_frame = frame_of(start_beat);
            let end_frame = frame_of(end_beat);
            let frames = end_frame.saturating_sub(start_frame).max(1);
            let needed_sec = frames as f64 / BEAT_FPS;
            let max_offset = (cand.duration() - needed_sec).max(0.0);
            let trim_start = cand.start + chosen.offset.clamp(0.0, max_offset);
            timed_shots.push(TimedShot {
                shot_id: cand.id,
                chapter: ch_idx,
                source: cand.source,
                part: cand.part,
                trim_start,
                focus_x: chosen.focus_x.clamp(0.0, 1.0),
                active_box: cand.active_box,
                start_beat,
                beat_span,
                start_frame,
                frames,
                on_drop: i == 0 && sch.starts_on_drop,
                is_last: false,
            });
            cursor = end_beat;
        }
        timed_chapters.push(TimedChapter {
            index: ch_idx,
            name: ch.name.clone(),
            start_sec: chapter_start_frame as f64 / BEAT_FPS,
            end_sec: chapter_end_frame as f64 / BEAT_FPS,
            starts_on_drop: sch.starts_on_drop,
        });
        for voice in ch.voices.iter().take(2) {
            voice_requests.push((ch_idx, voice));
        }
    }

    if let Some(last) = timed_shots.last_mut() {
        last.is_last = true;
        last.frames += END_HOLD_FRAMES;
    }
    if let Some(last_ch) = timed_chapters.last_mut()
        && let Some(last_shot) = timed_shots.last()
    {
        last_ch.end_sec = (last_shot.start_frame + last_shot.frames) as f64 / BEAT_FPS;
    }

    let total_frames = timed_shots.last().map_or(0, |s| s.start_frame + s.frames);
    let total_duration = total_frames as f64 / BEAT_FPS;
    let voices = place_voices(&timed_chapters, &voice_requests, recognized_voices, total_duration);
    TimedMontage {
        plan: plan.clone(),
        chapters: timed_chapters,
        shots: timed_shots,
        voices,
        total_frames,
        total_duration,
    }
}

/// Maps `count` agent chapters onto `song.chapters` while preserving drop alignments.
fn align_chapters(song: &SongWindow, count: usize) -> Vec<SongChapter> {
    if count == 0 || song.chapters.is_empty() {
        return Vec::new();
    }
    if count == song.chapters.len() {
        return song.chapters.clone();
    }
    if count < song.chapters.len() {
        // Merge trailing chapters so earlier drops stay intact.
        let mut merged = song.chapters[..count].to_vec();
        if let (Some(last), Some(tail)) = (merged.last_mut(), song.chapters.last()) {
            last.end_beat = tail.end_beat;
            last.end_sec = tail.end_sec;
        }
        return merged;
    }
    // More agent chapters than song chapters: split the longest chapter(s) on 4-beat boundaries.
    let mut result = song.chapters.clone();
    while result.len() < count {
        let Some((idx, _)) = result
            .iter()
            .enumerate()
            .filter(|(_, c)| c.end_beat - c.start_beat >= 8)
            .max_by_key(|(_, c)| c.end_beat - c.start_beat)
        else {
            break;
        };
        let c = result[idx].clone();
        let mid = c.start_beat + ((c.end_beat - c.start_beat) / 2 / 4).max(1) * 4;
        let mid_sec = song.beats[mid] - song.start;
        result[idx].end_beat = mid;
        result[idx].end_sec = mid_sec;
        result.insert(
            idx + 1,
            SongChapter {
                index: idx + 1,
                kind: c.kind,
                start_beat: mid,
                end_beat: c.end_beat,
                starts_on_drop: false,
                start_sec: mid_sec,
                end_sec: c.end_sec,
                target_shots: (c.target_shots / 2).max(2),
            },
        );
    }
    for (i, ch) in result.iter_mut().enumerate() {
        ch.index = i;
    }
    result
}

/// Places voice lines cleanly without overlap, aligning drop-anchored key words to chapter drops.
pub(super) fn place_voices(
    chapters: &[TimedChapter],
    requests: &[(usize, &ChosenVoice)],
    recognized: &[BeatVoiceLine],
    total_duration: f64,
) -> Vec<PlacedVoice> {
    if total_duration < 1.0 || requests.is_empty() {
        return Vec::new();
    }
    let mut placed: Vec<PlacedVoice> = Vec::new();
    let mut count_in_chapter: Vec<usize> = vec![0; chapters.len()];

    for &(ch_idx, voice) in requests {
        let Some(chapter) = chapters.get(ch_idx) else { continue };
        let duration = (voice.end - voice.start).clamp(0.0, MAX_VOICE_DURATION);
        if duration < MIN_VOICE_DURATION {
            continue;
        }
        let slot_in_chapter = count_in_chapter[ch_idx];
        count_in_chapter[ch_idx] += 1;

        let anchor_word_offset =
            voice.anchor_time.filter(|&t| t >= voice.start && t <= voice.end).map(|t| t - voice.start).or_else(|| {
                let word = voice.anchor_word.as_deref()?.trim().to_lowercase();
                if word.is_empty() {
                    return None;
                }
                find_word_time(recognized, voice.source, voice.part, voice.start, voice.end, &word)
                    .map(|t| (t - voice.start).clamp(0.0, duration))
            });

        let wants_drop = voice.anchor_at.as_deref() == Some("drop") || anchor_word_offset.is_some();
        let next_drop = chapters.get(ch_idx + 1).filter(|next| next.starts_on_drop).map(|next| next.start_sec);

        let desired = if wants_drop && let Some(word_off) = anchor_word_offset {
            let drop_time = if chapter.starts_on_drop && chapter.start_sec >= word_off + 0.1 {
                chapter.start_sec
            } else {
                next_drop.unwrap_or(chapter.start_sec + word_off + 0.2)
            };
            (drop_time - word_off).max(0.1)
        } else if slot_in_chapter == 0 {
            if chapter.starts_on_drop {
                // Let the drop breathe for a beat before the chapter's radio line enters, unless very short chapter.
                let after_drop = chapter.start_sec + 0.45;
                if after_drop + duration <= chapter.end_sec - 0.1 { after_drop } else { chapter.start_sec + 0.1 }
            } else {
                chapter.start_sec + 0.25
            }
        } else {
            let mid = (chapter.start_sec + chapter.end_sec) * 0.5;
            mid.min((chapter.end_sec - duration - 0.15).max(chapter.start_sec + 0.2))
        };

        let min_start = placed.last().map_or(0.1, |prev| prev.at + prev.duration + MIN_VOICE_GAP);
        let max_start = (total_duration - duration - 0.6).max(0.1);
        let at = desired.max(min_start);
        if at > max_start {
            continue;
        }
        let word_times = build_word_times(recognized, voice, at, duration);
        placed.push(PlacedVoice {
            chapter: ch_idx,
            source: voice.source,
            part: voice.part,
            src_start: voice.start,
            src_end: voice.start + duration,
            at,
            duration,
            text: voice.text.trim().to_owned(),
            word_times,
        });
    }
    placed
}

/// Normalizes a token for anchor matching (treating spoken digits like `"0"` and `"zero"` as equal).
fn normalize_anchor_word(raw: &str) -> String {
    let cleaned: String = raw.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    match cleaned.as_str() {
        "0" => "zero".into(),
        "1" => "one".into(),
        "2" => "two".into(),
        "3" => "three".into(),
        "4" => "four".into(),
        "5" => "five".into(),
        "6" => "six".into(),
        "7" => "seven".into(),
        "8" => "eight".into(),
        "9" => "nine".into(),
        "10" => "ten".into(),
        _ => cleaned,
    }
}

/// Finds the timestamp of a key word inside the recognized words for `[start..end]`.
fn find_word_time(
    recognized: &[BeatVoiceLine],
    source: usize,
    part: usize,
    start: f64,
    end: f64,
    needle: &str,
) -> Option<f64> {
    let needle = normalize_anchor_word(needle);
    recognized
        .iter()
        .filter(|line| line.source == source && line.part == part)
        .flat_map(|line| &line.words)
        .find(|w| w.start >= start - 0.25 && w.end <= end + 0.25 && normalize_anchor_word(&w.text) == needle)
        .map(|w| w.start)
}

/// Builds montage-relative start times for each word in `voice.text`.
fn build_word_times(recognized: &[BeatVoiceLine], voice: &ChosenVoice, at: f64, duration: f64) -> Vec<f64> {
    let caption_words: Vec<&str> = voice.text.split_whitespace().collect();
    if caption_words.is_empty() {
        return Vec::new();
    }
    let matched: Vec<f64> = recognized
        .iter()
        .filter(|line| line.source == voice.source && line.part == voice.part)
        .flat_map(|line| &line.words)
        .filter(|w| w.end > voice.start - 0.08 && w.start < voice.end + 0.08)
        .map(|w| at + (w.start - voice.start).clamp(0.0, duration))
        .collect();
    if matched.len() == caption_words.len() {
        return matched;
    }
    let n = caption_words.len() as f64;
    (0..caption_words.len()).map(|i| at + duration * (i as f64 / n)).collect()
}

/// Earliest chronological sequence that covers every slot at normal pace.
/// Return how far to advance so later chapters cannot reuse or go behind it.
fn matching_shots(
    beats: &[f64],
    kind: SectionKind,
    count: usize,
    shots: &[&BeatShotCandidate],
) -> Option<(Vec<usize>, usize)> {
    if shots.len() < count {
        return None;
    }
    let mut available = shots.iter();
    let mut cursor = 0;
    let mut ids = Vec::new();
    for span in distribute_beats(beats.len() - 1, count, kind, Pace::Normal) {
        let length = beats[cursor + span] - beats[cursor];
        let shot = available.find(|s| s.duration() + DURATION_TOLERANCE >= length)?;
        ids.push(shot.id);
        cursor += span;
    }
    Some((ids, shots.len() - available.len()))
}

/// Return no suggestions when the original targets fit. Otherwise provide a
/// feasible sequence for each chapter. The picker can still substitute other shots.
pub(super) fn fit_song(song: &mut SongWindow, candidates: &[BeatShotCandidate]) -> Option<Vec<Vec<usize>>> {
    let mut seen = BTreeSet::new();
    let allow_flagged = BeatShotCandidate::allow_flagged(candidates);
    let mut shots: Vec<_> = candidates.iter().filter(|s| seen.insert(s.id) && s.usable(allow_flagged)).collect();
    shots.sort_by(|a, b| a.source.cmp(&b.source).then(a.start.total_cmp(&b.start)));
    let mut available = shots.as_slice();
    if !song.chapters.is_empty()
        && song.chapters.iter().all(|ch| {
            let beats = &song.beats[ch.start_beat..=ch.end_beat];
            let Some((_, used)) = matching_shots(beats, ch.kind, ch.target_shots, available) else {
                return false;
            };
            available = &available[used..];
            true
        })
    {
        return Some(Vec::new());
    }

    // Prefer keeping chapter boundaries, then fewer, longer cuts. Only the final
    // chapter may end early. Use the same beat allocation as the renderer.
    let mut examples = Vec::new();
    let mut remaining = shots.as_slice();
    for ch in &mut song.chapters {
        let original_end = ch.end_beat;
        let fit = (ch.start_beat + 1..=original_end).rev().find_map(|end| {
            let beats = &song.beats[ch.start_beat..=end];
            (1..=(beats.len() - 1).min(remaining.len()))
                .filter_map(|count| matching_shots(beats, ch.kind, count, remaining))
                .min_by_key(|(_, used)| *used)
                .map(|(ids, used)| (end, ids, used))
        });
        let Some((end, ids, used)) = fit else { break };
        ch.end_beat = end;
        ch.end_sec = song.beats[end] - song.start;
        ch.target_shots = ids.len();
        examples.push(ids);
        remaining = &remaining[used..];
        if end != original_end || remaining.is_empty() {
            break;
        }
    }
    song.chapters.truncate(examples.len());
    song.beats.truncate(song.chapters.last()?.end_beat + 1);
    Some(examples)
}

/// Checks an agent's `BeatPlan` and returns concrete mistakes to fix before rendering.
pub(super) fn validate_plan(
    plan: &BeatPlan,
    song: &SongWindow,
    candidates: &[BeatShotCandidate],
    sources: &[BeatSource],
    recognized: &[BeatVoiceLine],
    constrained: bool,
) -> Vec<String> {
    let mut mistakes = Vec::new();
    if plan.chapters.is_empty() {
        mistakes.push("No chapters were returned. Return one chapter for each song chapter.".into());
        return mistakes;
    }
    if constrained && plan.chapters.len() != song.chapters.len() {
        mistakes.push(format!("Return exactly {} chapters to match the song.", song.chapters.len()));
    } else if plan.chapters.len() < 2 && song.chapters.len() >= 2 {
        mistakes.push("Only one chapter was returned. Use at least two chapters.".into());
    }

    let allow_flagged = BeatShotCandidate::allow_flagged(candidates);
    let song_chapters = align_chapters(song, plan.chapters.len());
    let mut used_shots: BTreeSet<usize> = BTreeSet::new();
    let mut last_chapter_time_by_source: std::collections::BTreeMap<usize, f64> = std::collections::BTreeMap::new();

    for (ch_idx, chapter) in plan.chapters.iter().enumerate() {
        let label = format!("Chapter {} ({})", ch_idx + 1, chapter.name);
        if chapter.shots.is_empty() {
            mistakes.push(format!("{label} has no shots."));
            continue;
        }
        if chapter.voices.len() > 2 {
            mistakes.push(format!(
                "{label} has {} voice lines; keep at most 1 or 2 short voice lines per chapter.",
                chapter.voices.len()
            ));
        }
        let sch = song_chapters.get(ch_idx);
        if let Some(s) = sch {
            let ch_beats = s.end_beat.saturating_sub(s.start_beat);
            let max_avg = match (s.kind, plan.pace) {
                (SectionKind::Loud, Pace::Normal | Pace::Faster) => 3.0,
                (SectionKind::Loud, Pace::Slower) => 4.5,
                (SectionKind::Quiet, _) => 4.5,
            };
            let minimum = ((ch_beats as f64 / max_avg).ceil() as usize).max(2);
            let min_shots = minimum.min(if constrained { s.target_shots } else { ch_beats });
            if chapter.shots.len() > ch_beats {
                mistakes.push(format!("{label} has more shots than beats. Pick at most {ch_beats}."));
            }
            if chapter.shots.len() < min_shots {
                mistakes.push(format!(
                    "{label} only has {} shot(s) for {} beats; pick at least {} shots so cuts stay on the beat.",
                    chapter.shots.len(),
                    ch_beats,
                    min_shots
                ));
            }
        }
        let spans = sch
            .map(|s| distribute_beats(s.end_beat.saturating_sub(s.start_beat), chapter.shots.len(), s.kind, plan.pace))
            .unwrap_or_default();
        let mut beat_cursor = sch.map_or(0, |s| s.start_beat);
        let mut chapter_min_by_source: std::collections::BTreeMap<usize, f64> = std::collections::BTreeMap::new();

        for (i, shot) in chapter.shots.iter().enumerate() {
            if !used_shots.insert(shot.id) {
                mistakes.push(format!("Shot #{} is used twice ({label}). Never reuse a shot.", shot.id));
                continue;
            }
            let Some(cand) = candidates.iter().find(|c| c.id == shot.id) else {
                mistakes.push(format!("Shot #{} does not exist in the contact sheets ({label}).", shot.id));
                continue;
            };
            if cand.is_black {
                mistakes.push(format!("Shot #{} is black or blank ({label}). Pick a visible shot.", shot.id));
            }
            if !allow_flagged && cand.is_title_card {
                mistakes.push(format!(
                    "Shot #{} looks like a title card or logo slate ({label}). Pick real action footage.",
                    shot.id
                ));
            }
            if !allow_flagged && cand.is_interview {
                mistakes.push(format!(
                    "Shot #{} looks like a talking-head interview ({label}). Avoid interviews.",
                    shot.id
                ));
            }
            if let Some(&span) = spans.get(i) {
                let end_beat = (beat_cursor + span).min(song.beats.len().saturating_sub(1));
                let slot_sec = song.beats[end_beat] - song.beats[beat_cursor];
                beat_cursor = end_beat;
                if cand.duration() + DURATION_TOLERANCE < slot_sec {
                    mistakes.push(format!(
                        "Shot #{} is only {:.2}s long, too short for its {:.2}s beat slot in {label}. Pick a longer shot.",
                        shot.id,
                        cand.duration(),
                        slot_sec
                    ));
                }
            }
            chapter_min_by_source.entry(cand.source).and_modify(|t| *t = t.min(cand.start)).or_insert(cand.start);
        }

        // Check story order within the same source across chapters: a later chapter should not jump far backwards.
        for (&src, &min_start) in &chapter_min_by_source {
            if let Some(&prev_min) = last_chapter_time_by_source.get(&src)
                && min_start + BACKWARD_ORDER_SLACK < prev_min
            {
                mistakes.push(format!(
                    "{label} jumps backwards in source {} ({:.1}s after {:.1}s in an earlier chapter). Keep shots in story order.",
                    src + 1,
                    min_start,
                    prev_min
                ));
            }
        }
        for (src, min_start) in chapter_min_by_source {
            last_chapter_time_by_source.entry(src).and_modify(|t| *t = t.max(min_start)).or_insert(min_start);
        }

        // Validate voice lines.
        for voice in &chapter.voices {
            validate_voice(&label, voice, sources, recognized, &mut mistakes);
        }
    }

    // Check that placed voices do not collide or get dropped due to overlap.
    let timed = build_timed_montage(song, plan, candidates, recognized);
    let asked_voices: usize = plan.chapters.iter().map(|c| c.voices.len().min(2)).sum();
    if asked_voices > 0 && timed.voices.len() < asked_voices {
        mistakes.push(format!(
            "Only {} of {} chosen voice lines fit without overlapping. Keep voice lines shorter or fewer.",
            timed.voices.len(),
            asked_voices
        ));
    }
    mistakes
}

fn validate_voice(
    label: &str,
    voice: &ChosenVoice,
    sources: &[BeatSource],
    recognized: &[BeatVoiceLine],
    mistakes: &mut Vec<String>,
) {
    let Some(source) = sources.iter().find(|s| s.index == voice.source) else {
        mistakes.push(format!("{label}: voice source {} does not exist.", voice.source));
        return;
    };
    let Some(part) = source.parts.iter().find(|p| p.index == voice.part) else {
        mistakes.push(format!("{label}: voice part {} of source {} does not exist.", voice.part, voice.source));
        return;
    };
    let dur = voice.end - voice.start;
    if dur < MIN_VOICE_DURATION || dur > MAX_VOICE_DURATION {
        mistakes.push(format!(
            "{label}: voice line \"{}\" ({:.2}s) must be between {:.1}s and {:.1}s.",
            voice.text, dur, MIN_VOICE_DURATION, MAX_VOICE_DURATION
        ));
        return;
    }
    if voice.start < part.start - 0.1 || voice.end > part.end + 0.1 {
        mistakes.push(format!(
            "{label}: voice line {:.2}s-{:.2}s lies outside downloaded part {:.1}s-{:.1}s.",
            voice.start, voice.end, part.start, part.end
        ));
        return;
    }
    if voice.text.split_whitespace().count() < 2 {
        mistakes.push(format!("{label}: voice line \"{}\" is too short; use a complete spoken phrase.", voice.text));
        return;
    }
    // Check that start/end do not slice through the middle of a recognized word.
    let part_words: Vec<_> = recognized
        .iter()
        .filter(|line| line.source == voice.source && line.part == voice.part)
        .flat_map(|line| &line.words)
        .collect();
    if !part_words.is_empty() {
        let covered = part_words.iter().filter(|w| w.end > voice.start + 0.05 && w.start < voice.end - 0.05).count();
        if covered < 2 {
            mistakes.push(format!(
                "{label}: voice range {:.2}s-{:.2}s has fewer than 2 recognized words (\"{}\" ). Use exact times from the transcript.",
                voice.start, voice.end, voice.text
            ));
        }
        let mid_cut = part_words.iter().any(|w| {
            let cuts_start = w.start + 0.12 < voice.start && voice.start + 0.12 < w.end;
            let cuts_end = w.start + 0.12 < voice.end && voice.end + 0.12 < w.end;
            cuts_start || cuts_end
        });
        if mid_cut {
            mistakes.push(format!(
                "{label}: voice line \"{}\" ({:.2}s-{:.2}s) cuts mid-word. Align start and end to whole phrase boundaries.",
                voice.text, voice.start, voice.end
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use takeworks_beat::{Accent, BeatMap, Section, SectionKind};

    use super::*;
    use crate::maker::beat::{ActiveBox, BeatChapter, BeatPart, ChosenShot, RecognizedWord};

    fn sample_song() -> BeatMap {
        // 120 BPM (0.5s per beat) for 80 seconds, quiet 0..24s, drop at 24s (beat 48), loud 24..64s.
        let beats: Vec<f64> = (0..=160).map(|i| i as f64 * 0.5).collect();
        let bars: Vec<f64> = beats.iter().step_by(4).copied().collect();
        let accents: Vec<Accent> = beats.iter().map(|&time| Accent { time, strength: 0.8 }).collect();
        let sections = vec![
            Section { start: 0.0, end: 24.0, kind: SectionKind::Quiet },
            Section { start: 24.0, end: 64.0, kind: SectionKind::Loud },
            Section { start: 64.0, end: 80.0, kind: SectionKind::Quiet },
        ];
        BeatMap {
            bpm: 120.0,
            steady: true,
            confidence: 0.95,
            phase_confidence: 0.95,
            bar_confidence: 0.9,
            beats,
            bars,
            accents,
            sections,
            drops: vec![24.0],
        }
    }

    fn candidate(id: usize, source: usize, start: f64, len: f64) -> BeatShotCandidate {
        BeatShotCandidate {
            id,
            source,
            part: 0,
            start,
            end: start + len,
            thumb_at: start + len * 0.4,
            active_box: ActiveBox::default(),
            is_black: false,
            is_title_card: false,
            is_interview: false,
        }
    }

    #[test]
    fn ample_footage_accepts_two_chapters_for_a_longer_song() {
        let mut song = select_song_window(&sample_song(), String::new(), String::new(), true, 34.49);
        let shots: Vec<_> = (1..=96).map(|i| candidate(i, 0, i as f64 * 5.0, 5.0)).collect();
        assert_eq!(fit_song(&mut song, &shots), Some(vec![]));
        assert!(song.chapters.len() > 2);
        let mut ids = 1..;
        let chapters = align_chapters(&song, 2)
            .into_iter()
            .map(|ch| BeatChapter {
                name: String::new(),
                voices: Vec::new(),
                shots: ids
                    .by_ref()
                    .take(ch.end_beat - ch.start_beat)
                    .map(|id| ChosenShot { id, focus_x: 0.5, offset: 0.0 })
                    .collect(),
            })
            .collect();
        let plan =
            BeatPlan { name: String::new(), pace: Pace::Normal, show_captions: false, caption_size: 1.0, chapters };
        assert_eq!(validate_plan(&plan, &song, &shots, &[], &[], false), Vec::<String>::new());
        assert!(validate_plan(&plan, &song, &shots, &[], &[], true).iter().any(|e| e.contains("exactly")));
    }

    #[test]
    fn six_shots_in_32_seconds_fit_a_34_49_second_song() {
        let mut map = sample_song();
        map.beats = (0..=68).map(|i| i as f64 * 34.49 / 68.0).collect();
        map.drops.clear();
        let mut song = select_song_window(&map, String::new(), String::new(), true, 34.49);
        assert!((song.beats.last().unwrap() - 34.49).abs() < 1e-6);
        let candidates: Vec<_> = (0..6).map(|i| candidate(i + 1, 0, i as f64 * 32.0 / 6.0, 32.0 / 6.0)).collect();
        let ids = fit_song(&mut song, &candidates).unwrap();
        assert_eq!(song.chapters.iter().map(|ch| ch.target_shots).sum::<usize>(), 6);
        assert!(song.beats.last().unwrap() - song.start <= 32.0);
        let plan = BeatPlan {
            name: String::new(),
            pace: Pace::Normal,
            show_captions: false,
            caption_size: 1.0,
            chapters: ids
                .into_iter()
                .map(|ids| BeatChapter {
                    name: String::new(),
                    voices: vec![],
                    shots: ids.into_iter().map(|id| ChosenShot { id, focus_x: 0.5, offset: 0.0 }).collect(),
                })
                .collect(),
        };
        assert_eq!(validate_plan(&plan, &song, &candidates, &[], &[], true), Vec::<String>::new());
        let timed = build_timed_montage(&song, &plan, &candidates, &[]);
        assert_eq!(timed.shots.len(), 6);
        assert!(timed.total_duration > 0.0 && timed.total_duration <= 32.0 + 1.2);
    }

    #[test]
    fn flagged_duplicate_and_too_short_candidates_do_not_buy_beats() {
        let mut song = select_song_window(&sample_song(), String::new(), String::new(), true, 34.49);
        let mut shots: Vec<_> = (1..=4).map(|id| candidate(id, 0, 0.0, 4.0)).collect();
        shots[0].is_interview = true;
        shots[1].is_black = true;
        shots[2].is_title_card = true;
        shots[3].end = 0.1;
        assert!(fit_song(&mut song.clone(), &shots).is_none());
        shots.push(candidate(5, 0, 0.0, 1.1));
        shots.push(shots.last().unwrap().clone());
        assert_eq!(fit_song(&mut song, &shots), Some(vec![vec![5]]));
        assert_eq!(song.beats.len(), 3);
    }

    #[test]
    fn exact_30fps_beat_rounding_has_zero_cumulative_drift() {
        // Non-integer frames per beat: 127.3 BPM -> 0.47132757s/beat -> ~14.1398 frames/beat.
        let beat_sec = 60.0 / 127.3;
        let beats: Vec<f64> = (0..=72).map(|i| 100.0 + i as f64 * beat_sec).collect();
        let song = SongWindow {
            audio_rel: "music/song.m4a".into(),
            credit_name: "Test".into(),
            is_user_song: true,
            bpm: 127.3,
            start: beats[0],
            beats: beats.clone(),
            chapters: vec![
                SongChapter {
                    index: 0,
                    kind: SectionKind::Quiet,
                    start_beat: 0,
                    end_beat: 8,
                    starts_on_drop: false,
                    start_sec: 0.0,
                    end_sec: beats[8] - beats[0],
                    target_shots: 4,
                },
                SongChapter {
                    index: 1,
                    kind: SectionKind::Loud,
                    start_beat: 8,
                    end_beat: 72,
                    starts_on_drop: true,
                    start_sec: beats[8] - beats[0],
                    end_sec: beats[72] - beats[0],
                    target_shots: 32,
                },
            ],
        };
        let cands: Vec<_> = (1..=40).map(|id| candidate(id, 0, id as f64 * 5.0, 4.0)).collect();
        let plan = BeatPlan {
            name: "Apollo".into(),
            pace: Pace::Normal,
            show_captions: true,
            caption_size: 1.0,
            chapters: vec![
                BeatChapter {
                    name: "Countdown".into(),
                    shots: (1..=4).map(|id| ChosenShot { id, focus_x: 0.5, offset: 0.0 }).collect(),
                    voices: Vec::new(),
                },
                BeatChapter {
                    name: "Liftoff".into(),
                    shots: (5..=36).map(|id| ChosenShot { id, focus_x: 0.5, offset: 0.0 }).collect(),
                    voices: Vec::new(),
                },
            ],
        };
        let mut ample = song.clone();
        assert_eq!(fit_song(&mut ample, &cands), Some(vec![]));
        assert_eq!(serde_json::to_value(&ample).unwrap(), serde_json::to_value(&song).unwrap());
        let timed = build_timed_montage(&ample, &plan, &cands, &[]);
        // Every single shot cut must sit within half a frame (<= 16.7 ms) of its exact beat time.
        for shot in &timed.shots {
            let cut_sec = shot.start_frame as f64 / BEAT_FPS;
            let expected_sec = beats[shot.start_beat] - beats[0];
            assert!(
                (cut_sec - expected_sec).abs() <= 0.5 / BEAT_FPS + 1e-9,
                "shot {} drifted: cut {cut_sec:.4}s vs beat {expected_sec:.4}s",
                shot.shot_id
            );
        }
        // First shot of chapter 1 lands on the exact drop beat.
        let drop_shot = timed.shots.iter().find(|s| s.chapter == 1).unwrap();
        assert!(drop_shot.on_drop && drop_shot.start_beat == 8);
        // Contiguous frames with zero gaps.
        for pair in timed.shots.windows(2) {
            assert_eq!(pair[0].start_frame + pair[0].frames, pair[1].start_frame);
        }
    }

    #[test]
    fn loud_sections_cut_faster_than_quiet_sections_and_pace_works() {
        let quiet = distribute_beats(8, 4, SectionKind::Quiet, Pace::Normal);
        let loud = distribute_beats(16, 12, SectionKind::Loud, Pace::Normal);
        let slow = distribute_beats(16, 6, SectionKind::Loud, Pace::Slower);
        assert_eq!(quiet.iter().sum::<usize>(), 8);
        assert_eq!(loud.iter().sum::<usize>(), 16);
        assert_eq!(slow.iter().sum::<usize>(), 16);
        let avg = |v: &[usize]| v.iter().sum::<usize>() as f64 / v.len() as f64;
        assert!(avg(&loud) < avg(&quiet), "loud ({}) should cut faster than quiet ({})", avg(&loud), avg(&quiet));
        assert!(
            avg(&slow) > avg(&loud),
            "slower pace ({}) should hold longer than normal ({})",
            avg(&slow),
            avg(&loud)
        );
    }

    #[test]
    fn drop_anchor_places_countdown_zero_on_the_drop_without_overlap() {
        let map = sample_song();
        let song = select_song_window(&map, "music/song.m4a".into(), "Void".into(), true, 36.0);
        // Window starts 8 beats (4.0s) before the 24.0s drop -> drop is at 4.0s of montage.
        assert!((song.start - 20.0).abs() < 0.01);
        assert!(song.chapters[1].starts_on_drop && (song.chapters[1].start_sec - 4.0).abs() < 0.01);

        let voice = BeatVoiceLine {
            id: 1,
            source: 0,
            part: 0,
            start: 11.72,
            end: 15.30,
            text: "Three, two, one, zero".into(),
            words: vec![
                RecognizedWord { text: "3".into(), start: 11.72, end: 12.40 },
                RecognizedWord { text: "2".into(), start: 12.60, end: 13.30 },
                RecognizedWord { text: "1".into(), start: 13.50, end: 14.20 },
                RecognizedWord { text: "0".into(), start: 14.62, end: 15.30 },
            ],
        };
        let chosen = ChosenVoice {
            source: 0,
            part: 0,
            start: 11.72,
            end: 15.30,
            text: "Three, two, one, zero".into(),
            anchor_word: Some("zero".into()),
            anchor_at: Some("drop".into()),
            anchor_time: None,
        };
        let second = ChosenVoice {
            source: 0,
            part: 0,
            start: 17.40,
            end: 19.20,
            text: "We have a liftoff".into(),
            anchor_word: None,
            anchor_at: None,
            anchor_time: None,
        };
        let chapters = vec![
            TimedChapter { index: 0, name: "Countdown".into(), start_sec: 0.0, end_sec: 4.0, starts_on_drop: false },
            TimedChapter { index: 1, name: "Liftoff".into(), start_sec: 4.0, end_sec: 12.0, starts_on_drop: true },
        ];
        let placed = place_voices(&chapters, &[(0, &chosen), (1, &second)], &[voice], 36.0);
        assert_eq!(placed.len(), 2);
        // "zero" is at offset (14.62 - 11.72) = 2.90s -> line starts at 4.0 - 2.90 = 1.10s!
        assert!((placed[0].at - 1.10).abs() < 0.02, "got {:.3}", placed[0].at);
        // Second line starts strictly after first line finishes + MIN_VOICE_GAP (never overlapping!).
        assert!(placed[1].at >= placed[0].at + placed[0].duration + MIN_VOICE_GAP - 1e-6);
    }

    #[test]
    fn validator_catches_duplicates_black_interviews_short_shots_order_and_mid_word_voices() {
        let map = sample_song();
        let song = select_song_window(&map, "music/song.m4a".into(), "Void".into(), true, 24.0);
        let sources = vec![BeatSource {
            index: 0,
            url: "https://youtu.be/abc".into(),
            title: "Apollo".into(),
            channel: "NASA".into(),
            duration: 120.0,
            is_free: true,
            language: Some("en".into()),
            parts: vec![BeatPart { index: 0, folder: "beat-src-0-0".into(), start: 0.0, end: 120.0, offset: 0.0 }],
        }];
        let mut cands = vec![
            candidate(1, 0, 50.0, 4.0),
            candidate(2, 0, 10.0, 4.0), // earlier than shot 1 -> backwards order!
            candidate(3, 0, 60.0, 0.3), // too short!
            candidate(4, 0, 70.0, 4.0),
            candidate(5, 0, 80.0, 4.0),
        ];
        cands[3].is_black = true;
        cands[4].is_interview = true;
        let voices = vec![BeatVoiceLine {
            id: 1,
            source: 0,
            part: 0,
            start: 10.0,
            end: 12.0,
            text: "We have liftoff".into(),
            words: vec![
                RecognizedWord { text: "We".into(), start: 10.0, end: 10.6 },
                RecognizedWord { text: "have".into(), start: 10.6, end: 11.2 },
                RecognizedWord { text: "liftoff".into(), start: 11.2, end: 12.0 },
            ],
        }];
        let bad_plan = BeatPlan {
            name: "Bad".into(),
            pace: Pace::Normal,
            show_captions: true,
            caption_size: 1.0,
            chapters: vec![
                BeatChapter {
                    name: "Ch1".into(),
                    shots: vec![
                        ChosenShot { id: 1, focus_x: 0.5, offset: 0.0 },
                        ChosenShot { id: 1, focus_x: 0.5, offset: 0.0 }, // duplicate
                        ChosenShot { id: 4, focus_x: 0.5, offset: 0.0 }, // black
                    ],
                    voices: vec![ChosenVoice {
                        source: 0,
                        part: 0,
                        start: 10.3, // mid-word!
                        end: 11.6,   // mid-word!
                        text: "We have liftoff".into(),
                        anchor_word: None,
                        anchor_at: None,
                        anchor_time: None,
                    }],
                },
                BeatChapter {
                    name: "Ch2".into(),
                    shots: vec![
                        ChosenShot { id: 2, focus_x: 0.5, offset: 0.0 }, // backwards
                        ChosenShot { id: 3, focus_x: 0.5, offset: 0.0 }, // too short
                        ChosenShot { id: 5, focus_x: 0.5, offset: 0.0 }, // interview
                    ],
                    voices: Vec::new(),
                },
            ],
        };
        let mistakes = validate_plan(&bad_plan, &song, &cands, &sources, &voices, false);
        let joined = mistakes.join("\n");
        assert!(joined.contains("used twice"), "{joined}");
        assert!(joined.contains("black"), "{joined}");
        assert!(joined.contains("interview"), "{joined}");
        assert!(joined.contains("too short"), "{joined}");
        assert!(joined.contains("jumps backwards"), "{joined}");
        assert!(joined.contains("cuts mid-word"), "{joined}");
    }
}
