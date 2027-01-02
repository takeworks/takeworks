//! Pre-publish redaction on a timeline: spoken word bleeps and face blur settings.
//!
//! Pure data and timeline-level resolution: no files or external programs are touched here.
//! Ranges stored on items use original source file pictures (at 30 fps) so moving, trimming,
//! splitting, or speeding up a clip keeps redactions locked to the exact speech or visual moment.

use serde::{Deserialize, Serialize};

use crate::{CutSpan, Item, Kind, Placed, Refused, Timeline, Track, Transcript};

/// Default face blur strength (0.1 to 1.0).
pub const DEFAULT_BLUR_STRENGTH: f64 = 0.6;

/// How a bleeped audio stretch is redacted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BleepStyle {
    /// Replace with a gentle 1 kHz tone with short fade edges.
    #[default]
    Tone,
    /// Clean mute with short fade edges.
    Mute,
}

/// One audio stretch to bleep or mute on an item, in original source file pictures (30 fps).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Bleep {
    /// First picture of the source file to redact.
    pub start: u32,
    /// Picture after the last redacted picture in the source file.
    pub end: u32,
    /// Tone or mute.
    #[serde(default)]
    pub style: BleepStyle,
}

impl Bleep {
    /// Creates a bleep span in source file pictures.
    pub const fn new(start: u32, end: u32, style: BleepStyle) -> Self {
        Self { start, end, style }
    }
}

/// Which faces to blur on a video clip or photo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FaceBlurMode {
    /// No face blur.
    #[default]
    Off,
    /// Blur every detected face.
    All,
    /// Keep the primary/largest speaker face sharp and blur bystanders.
    Others,
}

impl FaceBlurMode {
    /// Whether face blur is disabled.
    pub const fn is_off(self) -> bool {
        matches!(self, Self::Off)
    }
}

/// Face blur settings stored on an item.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FaceBlur {
    /// Which faces to blur (`all` or `others`).
    pub mode: FaceBlurMode,
    /// Blur intensity from 0.1 to 1.0.
    pub strength: f64,
    /// Optional start picture in the source file (original speed). `None` means the item's start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u32>,
    /// Optional end picture in the source file (original speed). `None` means the item's end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<u32>,
}

impl Default for FaceBlur {
    fn default() -> Self {
        Self { mode: FaceBlurMode::Off, strength: DEFAULT_BLUR_STRENGTH, from: None, until: None }
    }
}

impl FaceBlur {
    /// Clamps strength and ensures `from < until` if both are present.
    pub(crate) fn tidy(&mut self) {
        self.strength = if self.strength.is_finite() { self.strength.clamp(0.1, 1.0) } else { DEFAULT_BLUR_STRENGTH };
        if let (Some(from), Some(until)) = (self.from, self.until)
            && until <= from
        {
            self.until = Some(from + 1);
        }
    }
}

/// Strips outer punctuation and lowercases a spoken token for case-insensitive phrase matching.
fn normalize_token(token: &str) -> String {
    token.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()
}

/// Splits a sensitive word or phrase into normalized tokens.
fn phrase_tokens(phrase: &str) -> Vec<String> {
    phrase.split_whitespace().map(normalize_token).filter(|tok| !tok.is_empty()).collect()
}

/// Finds timeline picture spans matching any of `phrases` (case-insensitive words or multi-word phrases)
/// in `transcript`, returning sorted, merged [`CutSpan`]s.
pub fn match_bleep_words(transcript: &Transcript, phrases: &[String]) -> Vec<CutSpan> {
    let targets: Vec<Vec<String>> = phrases.iter().map(|p| phrase_tokens(p)).filter(|t| !t.is_empty()).collect();
    if targets.is_empty() || transcript.words.is_empty() {
        return Vec::new();
    }
    let spoken: Vec<String> = transcript.words.iter().map(|w| normalize_token(&w.text)).collect();
    let mut matched: Vec<CutSpan> = Vec::new();

    for i in 0..spoken.len() {
        for target in &targets {
            let len = target.len();
            if i + len > spoken.len() {
                continue;
            }
            if spoken[i..i + len].iter().zip(target).all(|(a, b)| a == b) {
                let start = transcript.words[i].start;
                let end = transcript.words[i + len - 1].end;
                if start < end {
                    matched.push(CutSpan::new(start, end));
                }
            }
        }
    }

    matched.sort_by_key(|span| (span.start, span.end));
    let mut merged: Vec<CutSpan> = Vec::with_capacity(matched.len());
    for span in matched {
        match merged.last_mut() {
            Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

/// Merges new bleeps into an item's existing list, letting newer spans override overlapped regions
/// and coalescing adjacent spans of the same style.
fn merge_bleeps(existing: &[Bleep], added: &[Bleep]) -> Vec<Bleep> {
    let mut current: Vec<Bleep> = existing.iter().copied().filter(|b| b.start < b.end).collect();
    for &new in added.iter().filter(|b| b.start < b.end) {
        let mut next = Vec::with_capacity(current.len() + 2);
        for old in current {
            if old.end <= new.start || old.start >= new.end {
                next.push(old);
            } else {
                if old.start < new.start {
                    next.push(Bleep { start: old.start, end: new.start, style: old.style });
                }
                if old.end > new.end {
                    next.push(Bleep { start: new.end, end: old.end, style: old.style });
                }
            }
        }
        next.push(new);
        current = next;
    }
    current.sort_by_key(|b| (b.start, b.end));
    let mut merged: Vec<Bleep> = Vec::with_capacity(current.len());
    for bleep in current {
        match merged.last_mut() {
            Some(last) if last.style == bleep.style && bleep.start <= last.end => {
                last.end = last.end.max(bleep.end);
            }
            _ => merged.push(bleep),
        }
    }
    merged
}

impl Timeline {
    /// Applies or clears audio bleeps on overlapping audible items without shifting video timing.
    pub(crate) fn bleep(
        &mut self,
        ranges: &[CutSpan],
        style: BleepStyle,
        ids: &[String],
        clear: bool,
    ) -> Result<(), Refused> {
        for id in ids {
            self.position(id)?;
        }
        let placed = self.placed();
        let targeted = |part: &Placed| ids.is_empty() || ids.contains(&part.item.id);

        // Verify no targeted item that would change is locked.
        let mut updates: Vec<(usize, Vec<Bleep>, bool)> = Vec::new();
        for part in &placed {
            if !targeted(part) {
                continue;
            }
            let mut item_added = Vec::new();
            if part.media.sound {
                for span in ranges.iter().filter(|s| s.start < s.end) {
                    let a = span.start.max(part.start);
                    let b = span.end.min(part.end());
                    if a >= b {
                        continue;
                    }
                    let file_start = part.picture(a - part.start);
                    let file_end = part.picture(b - part.start).max(file_start + 1);
                    item_added.push(Bleep::new(file_start, file_end, style));
                }
            }
            let will_clear = clear && !part.item.bleeps.is_empty();
            if !will_clear && item_added.is_empty() {
                continue;
            }
            if part.item.locked {
                return Err(Refused::Locked);
            }
            let place = self.position(&part.item.id)?;
            updates.push((place, item_added, will_clear));
        }

        for (place, added, will_clear) in updates {
            let item = &mut self.items[place];
            let base: Vec<Bleep> = if will_clear { Vec::new() } else { item.bleeps.clone() };
            item.bleeps = merge_bleeps(&base, &added);
        }
        Ok(())
    }

    /// Configures or clears face blur on video/photo items.
    pub(crate) fn blur_faces(
        &mut self,
        ids: &[String],
        mode: Option<FaceBlurMode>,
        strength: Option<f64>,
        start: Option<u32>,
        end: Option<u32>,
    ) -> Result<(), Refused> {
        let placed = self.placed();
        let mut plans: Vec<(usize, Option<FaceBlur>)> = Vec::new();

        for id in ids {
            let place = self.position(id)?;
            let item = &self.items[place];
            if item.locked {
                return Err(Refused::Locked);
            }
            let media = self.file_of(item).ok_or(Refused::NoMedia)?;
            let is_file = matches!(item.track, Track::Main | Track::Layer)
                && item.text.is_none()
                && item.shape.is_none()
                && matches!(media.kind, Kind::Video | Kind::Image | Kind::Scene);
            if !is_file {
                return Err(Refused::NoPicture);
            }
            if media.is_scene() {
                return Err(Refused::DrawnScene);
            }
            let mode = mode.unwrap_or(FaceBlurMode::Off);
            if mode.is_off() {
                plans.push((place, None));
                continue;
            }
            let part = placed.iter().find(|p| p.item.id == *id).ok_or(Refused::NoItem)?;
            let from = start.map(|s| {
                let offset = s.clamp(part.start, part.end()) - part.start;
                part.picture(offset)
            });
            let until = end.map(|e| {
                let offset = e.clamp(part.start, part.end()) - part.start;
                part.picture(offset)
            });
            let mut blur = FaceBlur {
                mode,
                strength: strength
                    .unwrap_or_else(|| item.face_blur.map_or(DEFAULT_BLUR_STRENGTH, |prev| prev.strength)),
                from,
                until,
            };
            blur.tidy();
            plans.push((place, Some(blur)));
        }

        for (place, blur) in plans {
            self.items[place].face_blur = blur;
        }
        Ok(())
    }
}

impl Item {
    /// Returns the item's bleeps that overlap its active played range `[from .. from + length)`.
    pub fn active_bleeps(&self) -> Vec<Bleep> {
        if self.bleeps.is_empty() {
            return Vec::new();
        }
        let file_from = self.speed.file(self.from);
        let file_to = self.speed.file(self.from + self.length);
        self.bleeps
            .iter()
            .filter_map(|b| {
                let a = b.start.max(file_from);
                let c = b.end.min(file_to);
                (a < c).then_some(Bleep { start: a, end: c, style: b.style })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{Command, History, Media, SpokenWord};

    use super::*;

    fn sample_timeline() -> Timeline {
        let mut timeline = Timeline::default();
        let media = timeline.add_media(Media {
            clip: "talk".into(),
            footage: "f-1".into(),
            kind: Kind::Video,
            frames: 300,
            sound: true,
            width: 1080,
            height: 1920,
            ..Media::default()
        });
        timeline
            .apply(&[Command::Add { media, track: None, index: None, start: 0, row: None, new_row: false }], None)
            .unwrap();
        timeline
    }

    #[test]
    fn matches_single_words_and_multiword_phrases_case_insensitively() {
        let word = |text: &str, start, end| SpokenWord {
            text: text.into(),
            item: "i2".into(),
            media: "m1".into(),
            file_at: start,
            start,
            end,
            filler: false,
        };
        let transcript = Transcript {
            words: vec![
                word("My", 0, 10),
                word("Password,", 10, 25),
                word("is", 25, 35),
                word("John", 40, 52),
                word("Doe!", 52, 66),
                word("Thanks.", 70, 90),
            ],
            ..Transcript::default()
        };
        let spans = match_bleep_words(&transcript, &["password".into(), "john doe".into(), "missing".into()]);
        assert_eq!(spans, vec![CutSpan::new(10, 25), CutSpan::new(40, 66)]);
    }

    #[test]
    fn bleep_and_face_blur_commands_serialize_and_undo_cleanly() {
        let mut timeline = sample_timeline();
        let mut history = History::default();
        let id = timeline.items[0].id.clone();

        // Apply bleep and face blur.
        let before = timeline.items.clone();
        timeline
            .apply(
                &[
                    Command::Bleep {
                        ranges: vec![CutSpan::new(30, 50), CutSpan::new(45, 70)],
                        style: BleepStyle::Tone,
                        ids: Vec::new(),
                        clear: false,
                    },
                    Command::BlurFaces {
                        ids: vec![id.clone()],
                        mode: Some(FaceBlurMode::Others),
                        strength: Some(0.8),
                        start: Some(15),
                        end: Some(120),
                    },
                ],
                Some(timeline.revision),
            )
            .unwrap();
        history.keep(before);

        // Video length must not shift when bleeping!
        assert_eq!(timeline.frames(), 300);
        assert_eq!(timeline.items[0].bleeps, vec![Bleep::new(30, 70, BleepStyle::Tone)]);
        assert_eq!(
            timeline.items[0].face_blur,
            Some(FaceBlur { mode: FaceBlurMode::Others, strength: 0.8, from: Some(15), until: Some(120) })
        );

        // Round-trip JSON serialization.
        let json = serde_json::to_string(&timeline).unwrap();
        let roundtrip: Timeline = serde_json::from_str(&json).unwrap();
        assert_eq!(roundtrip, timeline);

        // Backwards compatibility: legacy timeline JSON without bleeps or face_blur loads cleanly.
        let legacy = serde_json::json!({
            "revision": 2,
            "media": [{"id": "m1", "kind": "video", "clip": "a", "frames": 90, "sound": true, "w": 640, "h": 360}],
            "items": [{"id": "i1", "track": "main", "media": "m1", "length": 90}],
            "next": 2
        });
        let loaded: Timeline = serde_json::from_value(legacy).unwrap();
        assert!(loaded.items[0].bleeps.is_empty());
        assert!(loaded.items[0].face_blur.is_none());

        // Undo restores cleanly, redo brings redactions back.
        assert!(history.undo(&mut timeline));
        assert!(timeline.items[0].bleeps.is_empty() && timeline.items[0].face_blur.is_none());
        assert!(history.redo(&mut timeline));
        assert_eq!(timeline.items[0].bleeps.len(), 1);
        assert!(timeline.items[0].face_blur.is_some());

        // Clearing works via commands.
        timeline
            .apply(
                &[
                    Command::Bleep { ranges: Vec::new(), style: BleepStyle::Tone, ids: Vec::new(), clear: true },
                    Command::BlurFaces {
                        ids: vec![id],
                        mode: Some(FaceBlurMode::Off),
                        strength: None,
                        start: None,
                        end: None,
                    },
                ],
                Some(timeline.revision),
            )
            .unwrap();
        assert!(timeline.items[0].bleeps.is_empty() && timeline.items[0].face_blur.is_none());
    }
}
