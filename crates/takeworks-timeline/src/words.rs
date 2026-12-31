//! Editing a video by its words: turning spoken words, long silences and fillers into timeline commands.
//!
//! Everything here is pure: times are whole pictures at [`FPS`], and every edit returns standard [`Command`] values
//! so undo, layers, effects, music, speed and captions follow the exact same rules as hand edits.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::{Command, FPS, Item, Placed, Refused, SHORTEST, Speed, Timeline, Track, Word};

/// Hand corrections of heard words: `media_id -> (file_picture -> corrected_text)`.
pub type WordFixes = BTreeMap<String, BTreeMap<u32, String>>;

/// One word corrected by hand in heard speech.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordFix {
    /// The file the word belongs to.
    pub media: String,
    /// Original first picture of the word in the file (the word keeps its time).
    pub at: u32,
    /// What the word said right before this correction. Captions whose word no longer matches stay as changed by hand.
    pub was: String,
    /// The corrected spelling.
    pub text: String,
}

/// A word is heard once this first bit of it is, in file pictures (same rule as captions).
const ONSET: u32 = 12;
/// Silences strictly longer than this (0.7 s at 30 fps) are offered for shortening.
pub const LONG_SILENCE: u32 = 21;
/// Padding kept on each side of a shortened silence: 5 pictures (0.167 s, nearest whole picture >= 0.15 s).
pub const SILENCE_PAD: u32 = 5;
/// A pause at least this long (0.2 s) separates a hesitation filler from neighbouring words.
const BREATH: u32 = 6;

/// A stretch of the video to cut out, in whole pictures on the timeline at [`FPS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CutSpan {
    /// First picture to cut.
    pub start: u32,
    /// Picture after the last one to cut.
    pub end: u32,
}

impl CutSpan {
    /// A stretch from `start` up to `end`.
    pub const fn new(start: u32, end: u32) -> Self {
        Self { start, end }
    }
}

/// A word spoken on the timeline, with its picture range and whether it is a standalone filler.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SpokenWord {
    /// How it is written.
    pub text: String,
    /// The main-track item it comes from.
    pub item: String,
    /// The file it comes from.
    pub media: String,
    /// Original first picture of the word in its file.
    pub file_at: u32,
    /// Its first picture in the video.
    pub start: u32,
    /// Picture after its last one in the video.
    pub end: u32,
    /// Whether it is a standalone hesitation filler (um, uh, ừm, à, ờ, ...).
    pub filler: bool,
}

/// A silence longer than 0.7 s in a talking clip, and the stretch that would be cut out of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Silence {
    /// First picture of the silence in the video.
    pub start: u32,
    /// Picture after the last one of the silence in the video.
    pub end: u32,
    /// First picture that would be cut out.
    pub cut_start: u32,
    /// Picture after the last one that would be cut out.
    pub cut_end: u32,
}

impl Silence {
    /// The stretch that would be cut out of this silence.
    pub const fn cut(&self) -> CutSpan {
        CutSpan { start: self.cut_start, end: self.cut_end }
    }
}

/// Words cut out between two adjacent pieces of the same clip that can be brought back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CutOut {
    /// The item right before the cut.
    pub before: String,
    /// Picture in the video where the cut sits.
    pub at: u32,
    /// Played picture in the clip where the cut begins.
    pub from: u32,
    /// Played picture in the clip where the cut ends.
    pub to: u32,
    /// The words that were cut out here.
    pub words: Vec<String>,
}

/// What is spoken on the main track, along with long silences and words cut out between pieces.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Transcript {
    /// Words heard in the video, in timeline order.
    pub words: Vec<SpokenWord>,
    /// Long silences (> 0.7 s) that can be shortened.
    pub silences: Vec<Silence>,
    /// Words cut out between two pieces of the same clip.
    pub cut_out: Vec<CutOut>,
}

/// Whether `second` continues directly from `first` in the same file at the same speed.
fn is_continuous(first: &Placed, second: &Placed) -> bool {
    first.media.id == second.media.id
        && !first.media.is_scene()
        && first.item.speed == second.item.speed
        && first.item.from + first.item.length == second.item.from
}

/// Projects heard words of each file onto the main track of `timeline`.
///
/// Drawn scenes and muted/silent items are left out. Adjacent contiguous pieces of the same clip are treated as one
/// run for silence and filler checks, while gaps between pieces of the same clip become [`CutOut`] entries.
pub fn transcript_of(timeline: &Timeline, heard: &HashMap<String, Vec<Word>>) -> Transcript {
    let placed = timeline.placed();
    let main: Vec<Placed<'_>> = placed.into_iter().filter(|part| part.item.track == Track::Main).collect();
    let mut words = Vec::new();
    let mut silences = Vec::new();
    let mut cut_out = Vec::new();

    let mut i = 0;
    while i < main.len() {
        let first = main[i];
        let mut run_end = i + 1;
        while run_end < main.len() && is_continuous(&main[run_end - 1], &main[run_end]) {
            run_end += 1;
        }
        let run = &main[i..run_end];
        let run_start_frame = first.start;
        let run_end_frame = run[run.len() - 1].end();
        let can_talk = !first.media.is_scene() && run.iter().any(Placed::is_heard);
        if can_talk && let Some(file_words) = heard.get(&first.media.id) {
            let fixes = timeline.fixes.get(&first.media.id);
            let mut run_words: Vec<SpokenWord> = Vec::new();
            for part in run {
                if !part.is_heard() {
                    continue;
                }
                collect_item_words(part, file_words, fixes, &mut run_words);
            }
            mark_fillers(&mut run_words);
            collect_silences(run_start_frame, run_end_frame, &run_words, &mut silences);
            words.extend(run_words);
        }
        // Check for a cut-out stretch between the end of this run and the start of the next item.
        if let Some(next) = main.get(run_end) {
            let prev = run[run.len() - 1];
            if prev.media.id == next.media.id
                && !prev.media.is_scene()
                && prev.item.speed == next.item.speed
                && (prev.is_heard() || next.is_heard())
            {
                let gap_from = prev.item.from + prev.item.length;
                let gap_to = next.item.from;
                if gap_from < gap_to
                    && let Some(file_words) = heard.get(&prev.media.id)
                {
                    let fixes = timeline.fixes.get(&prev.media.id);
                    let cut_words = words_in_played_range(file_words, fixes, prev.item.speed, gap_from, gap_to);
                    if !cut_words.is_empty() {
                        cut_out.push(CutOut {
                            before: prev.item.id.clone(),
                            at: prev.end(),
                            from: gap_from,
                            to: gap_to,
                            words: cut_words,
                        });
                    }
                }
            }
        }
        i = run_end;
    }

    Transcript { words, silences, cut_out }
}

/// Words whose onset falls inside `[speed.file(played_from) .. speed.file(played_to))`.
fn words_in_played_range(
    file_words: &[Word],
    fixes: Option<&BTreeMap<u32, String>>,
    speed: Speed,
    played_from: u32,
    played_to: u32,
) -> Vec<String> {
    let range = speed.file(played_from)..speed.file(played_to);
    file_words
        .iter()
        .filter(|word| range.contains(&onset(word)))
        .map(|word| fixed_text(word, fixes).to_owned())
        .collect()
}

fn fixed_text<'a>(word: &'a Word, fixes: Option<&'a BTreeMap<u32, String>>) -> &'a str {
    fixes.and_then(|map| map.get(&word.start)).map_or(word.text.as_str(), String::as_str)
}

/// Applies any hand word corrections stored on `timeline` to the heard words of `media`, keeping every time intact.
pub fn apply_word_fixes(timeline: &Timeline, media: &str, mut words: Vec<Word>) -> Vec<Word> {
    let Some(fixes) = timeline.fixes.get(media) else { return words };
    for word in &mut words {
        if let Some(fixed) = fixes.get(&word.start) {
            word.text.clone_from(fixed);
        }
    }
    words
}

fn onset(word: &Word) -> u32 {
    word.start + word.end.saturating_sub(word.start).min(ONSET) / 2
}

fn collect_item_words(
    part: &Placed<'_>,
    file_words: &[Word],
    fixes: Option<&BTreeMap<u32, String>>,
    out: &mut Vec<SpokenWord>,
) {
    let speed = part.item.speed;
    let item_from = part.item.from;
    let item_to = item_from + part.item.length;
    let file_range = speed.file(item_from)..speed.file(item_to);
    let item_end = part.end();

    for word in file_words {
        if !file_range.contains(&onset(word)) {
            continue;
        }
        let played_start = speed.played(word.start).clamp(item_from, item_to);
        let played_end = speed.played(word.end).clamp(played_start, item_to);
        let start = part.start + (played_start - item_from);
        let end = (part.start + (played_end - item_from)).max(start + 1).min(item_end);
        if start < end {
            out.push(SpokenWord {
                text: fixed_text(word, fixes).to_owned(),
                item: part.item.id.clone(),
                media: part.media.id.clone(),
                file_at: word.start,
                start,
                end,
                filler: false,
            });
        }
    }
}

/// Finds silences longer than [`LONG_SILENCE`] inside a talking run, leaving [`SILENCE_PAD`] on both sides.
fn collect_silences(run_start: u32, run_end: u32, run_words: &[SpokenWord], out: &mut Vec<Silence>) {
    let Some((first, last)) = run_words.first().zip(run_words.last()) else { return };
    // Leading silence before the first spoken word.
    if first.start.saturating_sub(run_start) > LONG_SILENCE {
        let cut_end = first.start.saturating_sub(SILENCE_PAD);
        if cut_end > run_start {
            out.push(Silence { start: run_start, end: first.start, cut_start: run_start, cut_end });
        }
    }
    // Interior silences between consecutive words.
    for pair in run_words.windows(2) {
        let (prev, next) = (&pair[0], &pair[1]);
        let gap = next.start.saturating_sub(prev.end);
        if gap > LONG_SILENCE {
            let cut_start = prev.end + SILENCE_PAD;
            let cut_end = next.start.saturating_sub(SILENCE_PAD);
            if cut_end > cut_start {
                out.push(Silence { start: prev.end, end: next.start, cut_start, cut_end });
            }
        }
    }
    // Trailing silence after the last spoken word.
    if run_end.saturating_sub(last.end) > LONG_SILENCE {
        let cut_start = last.end + SILENCE_PAD;
        if run_end > cut_start {
            out.push(Silence { start: last.end, end: run_end, cut_start, cut_end: run_end });
        }
    }
}

/// Strips outer punctuation from a spoken token for filler comparison.
fn bare_token(word: &str) -> String {
    word.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Whether `word` ends with punctuation that sets off a clause or hesitation.
fn has_trailing_break(word: &str) -> bool {
    word.trim_end_matches(['"', '”', '’', '\'', ')'])
        .ends_with([',', '.', '?', '!', ';', ':', '…', '—', '-', '，', '。', '？', '！'])
}

/// Unmistakable hesitation fillers (English & Vietnamese) that are not ordinary content words.
fn is_pure_filler(bare: &str) -> bool {
    matches!(
        bare,
        "um" | "umm" | "ummm" | "uh" | "uhh" | "uhhh" | "uhm" | "uhmm" | "erm" | "ermm" | "ừm" | "ừmm" | "ờm" | "ờmm"
    )
}

/// Short words that are fillers ONLY when separated on both sides (never inside a clause like "đi đâu à?").
fn is_contextual_filler(bare: &str) -> bool {
    matches!(
        bare,
        "ờ" | "à" | "ừ" | "ơ" | "ơm" | "ah" | "ahh" | "ahhh" | "er" | "err" | "hm" | "hmm" | "hmmm" | "mm" | "mmm"
    )
}

fn is_candidate_filler(bare: &str) -> bool {
    is_pure_filler(bare) || is_contextual_filler(bare)
}

/// Marks standalone hesitation fillers in a run of words.
fn mark_fillers(words: &mut [SpokenWord]) {
    let bare: Vec<String> = words.iter().map(|word| bare_token(&word.text)).collect();
    // Compound hyphenated words like "uh-oh" are never standalone fillers.
    let single: Vec<bool> =
        words.iter().map(|word| !word.text.trim_matches(|c: char| !c.is_alphanumeric()).contains('-')).collect();

    for i in 0..words.len() {
        if !single[i] || !is_candidate_filler(&bare[i]) {
            continue;
        }
        let left_sep = i == 0
            || has_trailing_break(&words[i - 1].text)
            || words[i].start.saturating_sub(words[i - 1].end) >= BREATH
            || (single[i - 1] && is_candidate_filler(&bare[i - 1]));
        let right_sep = i + 1 == words.len()
            || has_trailing_break(&words[i].text)
            || words[i + 1].start.saturating_sub(words[i].end) >= BREATH
            || (single[i + 1] && is_candidate_filler(&bare[i + 1]));

        // Unmistakable fillers (um, uh, ừm, ờm) count wherever they stand as a separate word;
        // ambiguous words (à, ờ, ừ, ơ, ah, er, hmm, mm) require separation on both sides.
        words[i].filler = if is_pure_filler(&bare[i]) { true } else { left_sep && right_sep };
    }
}

/// Turns stretches of the video to cut out into a single list of standard timeline [`Command`]s.
///
/// Cuts land on whole pictures at [`FPS`]. Music stays where it is; layers and effects follow the picture they lie on,
/// and captions hide cut words automatically. Audio cuts get a 4 ms soft ramp in `takeworks-sound` so nothing clicks.
pub fn cut_words(timeline: &Timeline, cuts: &[CutSpan]) -> Result<Vec<Command>, Refused> {
    let total = timeline.frames();
    let merged = normalize_cuts(cuts, total);
    if merged.is_empty() {
        return Ok(Vec::new());
    }

    let placed = timeline.placed();
    let main: Vec<Placed<'_>> = placed.into_iter().filter(|part| part.item.track == Track::Main).collect();
    if main.is_empty() {
        return Ok(Vec::new());
    }

    // Refuse if any affected main item is locked or a drawn scene.
    for part in &main {
        let overlaps = merged.iter().any(|cut| part.start < cut.end && cut.start < part.end());
        if !overlaps {
            continue;
        }
        if part.item.locked {
            return Err(Refused::Locked);
        }
        if part.media.is_scene() {
            return Err(Refused::DrawnScene);
        }
    }

    let mut commands = Vec::new();
    let mut surviving_main_pieces: usize = 0;

    // Walk main-track items right to left so cutting later items never shifts the start of earlier ones.
    for part in main.iter().rev() {
        let s = part.start;
        let e = part.end();
        let clipped = clip_and_coalesce(&merged, s, e);
        if clipped.is_empty() {
            surviving_main_pieces += 1;
            continue;
        }

        let item = part.item;
        let mut cur_end = e;
        let cur_from = item.from;
        let mut deleted = false;
        let mut right_pieces: usize = 0;

        // Within an item, process cuts right to left. Only existing item IDs are referenced:
        // an interior cut splits at `b` (keeping `item.id` on the left) and trims `item.id` back to `a`.
        for (a, raw_b) in clipped.into_iter().rev() {
            let b = raw_b.min(cur_end);
            if a >= b {
                continue;
            }
            let left = a - s;
            let right = cur_end - b;
            match (left >= SHORTEST, right >= SHORTEST) {
                (true, true) => {
                    commands.push(Command::Split { id: item.id.clone(), at: b });
                    commands.push(Command::Trim { id: item.id.clone(), from: cur_from, length: left, start: None });
                    cur_end = a;
                    right_pieces += 1;
                }
                (false, true) => {
                    commands.push(Command::Trim {
                        id: item.id.clone(),
                        from: cur_from + (b - s),
                        length: right,
                        start: None,
                    });
                    cur_end = s + right;
                }
                (true, false) => {
                    commands.push(Command::Trim { id: item.id.clone(), from: cur_from, length: left, start: None });
                    cur_end = a;
                }
                (false, false) => {
                    commands.push(Command::Delete { ids: vec![item.id.clone()] });
                    deleted = true;
                }
            }
        }
        if !deleted {
            surviving_main_pieces += 1;
        }
        surviving_main_pieces += right_pieces;
    }

    if surviving_main_pieces == 0 {
        return Err(Refused::LastPicture);
    }

    Ok(commands)
}

/// Commands to shorten every long silence (> 0.7 s, leaving 0.15 s on both sides) in `transcript`.
pub fn cut_silences(timeline: &Timeline, transcript: &Transcript) -> Result<Vec<Command>, Refused> {
    let spans: Vec<CutSpan> = transcript.silences.iter().map(Silence::cut).collect();
    cut_words(timeline, &spans)
}

/// Commands to cut every standalone filler word in `transcript`.
pub fn cut_fillers(timeline: &Timeline, transcript: &Transcript) -> Result<Vec<Command>, Refused> {
    let spans: Vec<CutSpan> =
        transcript.words.iter().filter(|word| word.filler).map(|word| CutSpan::new(word.start, word.end)).collect();
    cut_words(timeline, &spans)
}

/// Commands to bring back a cut-out stretch between `before` and the item right after it on the main track.
pub fn restore_cut(timeline: &Timeline, before: &str, to: u32) -> Result<Vec<Command>, Refused> {
    let main: Vec<&Item> = timeline.items.iter().filter(|item| item.track == Track::Main).collect();
    let index = main.iter().position(|item| item.id == before).ok_or(Refused::NoItem)?;
    let item = main[index];
    if item.locked {
        return Err(Refused::Locked);
    }
    if timeline.media(&item.media).is_some_and(crate::Media::is_scene) {
        return Err(Refused::DrawnScene);
    }
    let next = *main.get(index + 1).ok_or(Refused::NoItem)?;
    if next.media != item.media || next.speed != item.speed {
        return Err(Refused::NoItem);
    }
    let gap_from = item.from + item.length;
    let target = to.min(next.from);
    if target <= gap_from {
        return Ok(Vec::new());
    }
    Ok(vec![Command::Trim { id: item.id.clone(), from: item.from, length: target - item.from, start: None }])
}

/// Sorts, clamps to `total`, and merges overlapping or touching cut spans.
fn normalize_cuts(cuts: &[CutSpan], total: u32) -> Vec<CutSpan> {
    let mut valid: Vec<CutSpan> = cuts
        .iter()
        .filter_map(|cut| {
            let start = cut.start.min(total);
            let end = cut.end.min(total);
            (start < end).then_some(CutSpan { start, end })
        })
        .collect();
    valid.sort_by_key(|cut| (cut.start, cut.end));
    let mut merged: Vec<CutSpan> = Vec::with_capacity(valid.len());
    for cut in valid {
        match merged.last_mut() {
            Some(last) if cut.start <= last.end => last.end = last.end.max(cut.end),
            _ => merged.push(cut),
        }
    }
    merged
}

/// Clips merged cuts to `[s..e)` and coalesces cuts separated by fewer than [`SHORTEST`] pictures,
/// because a surviving sliver shorter than [`SHORTEST`] cannot exist on the timeline.
fn clip_and_coalesce(merged: &[CutSpan], s: u32, e: u32) -> Vec<(u32, u32)> {
    let mut clipped: Vec<(u32, u32)> = Vec::new();
    for cut in merged {
        let a = cut.start.max(s);
        let b = cut.end.min(e);
        if a >= b {
            continue;
        }
        match clipped.last_mut() {
            Some(last) if a.saturating_sub(last.1) < SHORTEST => last.1 = last.1.max(b),
            _ => clipped.push((a, b)),
        }
    }
    clipped
}

/// Re-export [`FPS`] reference in doc-comments cleanly.
const _: u32 = FPS;

impl Timeline {
    /// Applies word corrections to `timeline.fixes` and updates any existing caption words that still match `fix.was`
    /// (words already changed by hand in a caption no longer match and stay as the user wrote them).
    pub(crate) fn fix_words(&mut self, fixes: &[WordFix]) -> Result<(), Refused> {
        if self.is_track_locked(Track::Main) {
            return Err(Refused::Locked);
        }
        let mut clean: Vec<WordFix> = Vec::with_capacity(fixes.len());
        for fix in fixes {
            let media = self.media(&fix.media).ok_or(Refused::NoMedia)?;
            if media.is_scene() {
                return Err(Refused::DrawnScene);
            }
            let text: String = fix.text.split_whitespace().collect::<Vec<_>>().join(" ");
            if text.is_empty() {
                return Err(Refused::NoWords);
            }
            let was: String = fix.was.split_whitespace().collect::<Vec<_>>().join(" ");
            clean.push(WordFix { media: fix.media.clone(), at: fix.at, was, text });
        }

        let captions_locked = self.is_track_locked(Track::Captions);
        for fix in &clean {
            self.fixes.entry(fix.media.clone()).or_default().insert(fix.at, fix.text.clone());
            if captions_locked {
                continue;
            }
            for place in 0..self.items.len() {
                let item = &self.items[place];
                if item.track != Track::Captions || item.media != fix.media {
                    continue;
                }
                if replace_caption_word(&mut self.items[place], fix.at, &fix.was, &fix.text) {
                    self.keep_within(place)?;
                }
            }
        }
        Ok(())
    }
}

/// Replaces the word at file picture `at` in a caption if it still matches `was` (untouched by hand).
/// Returns `true` when the caption was updated.
fn replace_caption_word(item: &mut Item, at: u32, was: &str, replacement: &str) -> bool {
    let (Some(text), Some(caption)) = (&item.text, &item.caption) else { return false };
    let tokens: Vec<&str> = text.words.split_whitespace().collect();
    let expected: Vec<&str> = was.split_whitespace().collect();
    if expected.is_empty() || tokens.len() != caption.words.len() {
        return false;
    }
    // Find the caption word whose file picture matches `at` (allow 1 picture tolerance for `tidy_words` clamping).
    let index = caption.words.iter().position(|offset| item.from + *offset == at).or_else(|| {
        caption.words.iter().enumerate().find_map(|(i, offset)| {
            let pic = item.from + *offset;
            (pic.abs_diff(at) <= 1 && tokens.get(i..i + expected.len()) == Some(expected.as_slice())).then_some(i)
        })
    });
    let Some(i) = index else { return false };
    if tokens.get(i..i + expected.len()) != Some(expected.as_slice()) {
        // Somebody already edited this word in the caption by hand: leave it as they wrote it.
        return false;
    }
    let mut updated: Vec<&str> = Vec::with_capacity(tokens.len() + 1);
    updated.extend_from_slice(&tokens[..i]);
    updated.push(replacement);
    updated.extend_from_slice(&tokens[i + expected.len()..]);
    let joined = updated.join(" ");
    if joined == text.words {
        return false;
    }
    item.say(joined);
    true
}
