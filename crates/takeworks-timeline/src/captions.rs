//! Captions: what somebody says, written on the picture while they say it.
//!
//! A caption belongs to the words in a file and not to a place in the video. [`Item::media`], [`Item::from`] and
//! [`Item::length`] say where it is spoken. Where it is seen follows from the items that use this file, so a caption
//! goes wherever its sentence goes, and words that were cut out are not shown.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Color, Font, Item, Placed, SHORTEST, Speed, Text, Timeline, Track,
    text::{DARK, WHITE, YELLOW},
};

/// A silence after which a new caption begins, in pictures.
const PAUSE: u32 = 18;
/// How long a caption stays after its last word, when nothing follows.
const LINGER: u32 = 12;
/// A caption stays until the next one when that comes this soon, so that nothing flickers.
const CLOSE: u32 = 20;
/// Something said faster than this goes with what follows.
const HASTY: u32 = 24;
/// A gap in which somebody takes a breath, in pictures. A capital after it begins a sentence.
const BREATH: u32 = 6;
/// The first word of a sentence waits this long for the others, in pictures.
const WAIT: u32 = 45;
/// Speech with fewer full stops than one in this many words was written down without them.
const UNMARKED: usize = 30;
/// The most words that can be shown at once, when not all of them are.
const MOST_AT_ONCE: u8 = 8;
/// A word is heard when the first bit of it is. This is how long that bit is at most, in pictures.
const ONSET: u32 = 12;

/// What makes a text a caption.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Caption {
    /// When each word is said, in pictures from the first one of the caption.
    pub words: Vec<u32>,
    /// How many words are seen at once. 0: all of them.
    pub at_once: u8,
    /// The colour of the word that is being said.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Color>,
    /// Fields of a newer version.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Looks for captions. Everything about them can be changed afterwards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionLook {
    /// White with a dark edge.
    #[default]
    Clean,
    /// The word that is being said lights up.
    Spoken,
    /// White on a dark box.
    Box,
    /// Two large words at a time.
    Pair,
    /// One very large word at a time.
    Single,
    /// Small and quiet, as in a film.
    Film,
}

impl CaptionLook {
    /// All of them, in the order they are offered.
    pub const ALL: [Self; 6] = [Self::Clean, Self::Spoken, Self::Box, Self::Pair, Self::Single, Self::Film];

    /// Words that look like this.
    pub fn text(self, words: &str) -> Text {
        let pale = Color([0xf6, 0xe7, 0xa6]);
        let (font, size, color, background, outline) = match self {
            Self::Clean | Self::Spoken => (Font::BeVietnam, 60.0, WHITE, None, Some(DARK)),
            Self::Box => (Font::BeVietnamMedium, 52.0, WHITE, Some(DARK), None),
            Self::Pair => (Font::BeVietnam, 100.0, WHITE, None, Some(DARK)),
            Self::Single => (Font::Anton, 150.0, YELLOW, None, Some(DARK)),
            Self::Film => (Font::BeVietnamMedium, 46.0, pale, None, Some(DARK)),
        };
        Text { words: words.to_owned(), font, size, color, background, outline, ..Text::default() }
    }

    /// How many words are seen at once, and the colour of the one being said.
    pub fn pace(self) -> (u8, Option<Color>) {
        match self {
            Self::Clean | Self::Box | Self::Film => (0, None),
            Self::Spoken => (0, Some(YELLOW)),
            Self::Pair => (2, Some(YELLOW)),
            Self::Single => (1, None),
        }
    }
}

/// A word somebody says, with its pictures in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// How it is written.
    pub text: String,
    /// Its first picture.
    pub start: u32,
    /// The picture after its last one.
    pub end: u32,
}

/// A caption at a place where it is seen.
#[derive(Debug, Clone, PartialEq)]
pub struct Line<'a> {
    /// The caption.
    pub item: &'a Item,
    /// Its first picture in the video.
    pub start: u32,
    /// The picture after its last one.
    pub end: u32,
    /// The picture of the file that is shown first.
    pub from: u32,
    /// How fast the file is played there.
    pub speed: Speed,
    /// The same as `from`, counted at that speed.
    played: u32,
    /// Those of its words that were not cut out.
    words: Range<usize>,
}

/// Something written on the picture that stays the same for some time.
#[derive(Debug, Clone, PartialEq)]
pub struct Writing<'a> {
    /// The item it comes from.
    pub item: &'a Item,
    /// What is seen, and how it looks.
    pub text: Cow<'a, Text>,
    /// The word with another colour, counted from 0.
    pub light: Option<(usize, Color)>,
    /// Its first picture in the video.
    pub start: u32,
    /// The picture after its last one.
    pub end: u32,
}

/// Where the words of a text are in it.
fn places(text: &str) -> Vec<Range<usize>> {
    let start = text.as_ptr() as usize;
    text.split_whitespace()
        .map(|word| {
            let at = word.as_ptr() as usize - start;
            at..at + word.len()
        })
        .collect()
}

/// A stretch of a file that is heard without a gap, whatever cuts are in it. It is counted at its speed.
struct Run<'a> {
    media: &'a str,
    track: Track,
    speed: Speed,
    from: u32,
    to: u32,
    start: u32,
}

fn runs<'a>(placed: &[Placed<'a>]) -> Vec<Run<'a>> {
    let mut parts: Vec<&Placed> =
        placed.iter().filter(|part| part.media.sound || part.item.track != Track::Layer).collect();
    parts.sort_by_key(|part| part.start);
    let mut runs: Vec<Run> = Vec::new();
    for part in parts {
        let (from, to) = (part.item.from, part.item.from + part.moving());
        let goes_on = |run: &&mut Run| {
            run.media == part.item.media
                && run.track == part.item.track
                && run.speed == part.item.speed
                && run.to == from
                && run.start + (run.to - run.from) == part.start
        };
        match runs.iter_mut().find(goes_on) {
            Some(run) => run.to = to,
            None => {
                let Item { media, track, speed, .. } = part.item;
                runs.push(Run { media, track: *track, speed: *speed, from, to, start: part.start });
            }
        }
    }
    runs
}

impl<'a> Line<'a> {
    fn seen(item: &'a Item, run: &Run) -> Option<Self> {
        let caption = item.caption.as_ref().filter(|_| item.media == run.media)?;
        let speed = run.speed;
        let own = (speed.played(item.from), speed.played(item.from + item.length));
        let (from, to) = (own.0.max(run.from), own.1.min(run.to));
        if to < from + SHORTEST {
            return None;
        }
        let is_heard = |i: &usize| {
            let start = item.from + caption.words[*i];
            let end = caption.words.get(i + 1).map_or(item.from + item.length, |next| item.from + next);
            let heard = start + end.saturating_sub(start).min(ONSET) / 2;
            (speed.file(from)..speed.file(to)).contains(&heard)
        };
        let mut heard = (0..caption.words.len()).filter(is_heard);
        let first = heard.next()?;
        let words = first..heard.next_back().unwrap_or(first) + 1;
        let (start, end) = (run.start + (from - run.from), run.start + (to - run.from));
        Some(Self { item, start, end, from: speed.file(from), speed, played: from, words })
    }

    /// The picture of the file at a picture of the video.
    pub fn picture(&self, at: u32) -> u32 {
        self.speed.file(self.played + at.saturating_sub(self.start))
    }

    /// How many pictures of it would be seen before the first one that is.
    pub(crate) fn hidden(&self) -> u32 {
        self.played.saturating_sub(self.speed.played(self.item.from))
    }

    /// How many of its words were cut out before the first one that is seen.
    pub fn first_word(&self) -> usize {
        self.words.start
    }

    /// What it says there.
    pub fn text(&self) -> &'a str {
        let text = self.item.text.as_ref().map_or("", |text| text.words.as_str());
        part_of(text, &places(text), &self.words)
    }

    /// What is seen while it lasts, one after the other.
    pub fn writings(&self) -> Vec<Writing<'a>> {
        let (Some(text), Some(caption)) = (&self.item.text, &self.item.caption) else { return Vec::new() };
        let places = places(&text.words);
        let count = if caption.at_once == 0 { usize::MAX } else { usize::from(caption.at_once) };
        // counted from the first word of the whole caption, so that a cut does not pair the words in another way
        let mut groups: Vec<Range<usize>> = Vec::new();
        for i in self.words.clone() {
            match groups.last_mut() {
                Some(group) if group.start / count == i / count => group.end = i + 1,
                _ => groups.push(i..i + 1),
            }
        }
        let starts_at = |word: usize| {
            if word == self.words.start {
                return self.start;
            }
            let said = self.speed.played(self.item.from + caption.words[word]);
            let said = i64::from(said) - i64::from(self.played) + i64::from(self.start);
            u32::try_from(said).unwrap_or(0).clamp(self.start, self.end)
        };
        let mut all = Vec::new();
        for (i, group) in groups.iter().enumerate() {
            let until = groups.get(i + 1).map_or(self.end, |next| starts_at(next.start));
            let mut words = part_of(&text.words, &places, group);
            if (1..=2).contains(&count) {
                // a comma means nothing when what follows it is not there
                words = words.trim_end_matches([',', '.', ';', ':', '…']);
            }
            if words.is_empty() {
                continue;
            }
            let text = if words == text.words {
                Cow::Borrowed(text)
            } else {
                Cow::Owned(Text { words: words.to_owned(), ..text.clone() })
            };
            // a word that is alone has nothing to stand out from
            let Some(light) = caption.light.filter(|_| group.len() > 1) else {
                all.push(Writing { item: self.item, text, light: None, start: starts_at(group.start), end: until });
                continue;
            };
            for word in group.clone() {
                let end = if word + 1 == group.end { until } else { starts_at(word + 1) };
                let light = Some((word - group.start, light));
                all.push(Writing { item: self.item, text: text.clone(), light, start: starts_at(word), end });
            }
        }
        all.retain(|writing| writing.end > writing.start);
        all
    }
}

fn part_of<'a>(text: &'a str, places: &[Range<usize>], words: &Range<usize>) -> &'a str {
    match (places.get(words.start), places.get(words.end.saturating_sub(1))) {
        (Some(first), Some(last)) if words.start < words.end => &text[first.start..last.end],
        _ => "",
    }
}

impl Timeline {
    /// The captions where they are seen, in the order of the video. Only one is seen at a time.
    pub fn captions(&self) -> Vec<Line<'_>> {
        let captions: Vec<&Item> = self.items.iter().filter(|item| item.track == Track::Captions).collect();
        if captions.is_empty() {
            return Vec::new();
        }
        let runs = runs(&self.placed());
        let seen = |run| captions.iter().filter_map(move |item| Line::seen(item, run));
        let mut lines: Vec<Line> = runs.iter().flat_map(seen).collect();
        lines.sort_by_key(|line| (line.start, line.end));
        for i in 1..lines.len() {
            lines[i - 1].end = lines[i - 1].end.min(lines[i].start);
        }
        lines.retain(|line| line.end > line.start);
        lines
    }

    /// Everything that is written on the picture. What comes later lies on top, so the captions are last.
    pub fn writings(&self) -> Vec<Writing<'_>> {
        let texts = self.layers().into_iter().filter_map(|part| {
            let text = Cow::Borrowed(part.item.text.as_ref()?);
            Some(Writing { item: part.item, text, light: None, start: part.start, end: part.end() })
        });
        let captions = self.captions().into_iter().filter(|line| !line.item.hidden);
        texts.chain(captions.flat_map(|line| line.writings())).collect()
    }

    /// What is written on this picture of the video.
    pub fn writings_at(&self, picture: u32) -> Vec<Writing<'_>> {
        self.writings().into_iter().filter(|writing| (writing.start..writing.end).contains(&picture)).collect()
    }

    /// Puts new captions on what is said in a file, in place of those it had.
    pub fn caption(&mut self, media: &str, captions: Vec<Item>) {
        let Some(file) = self.media(media).cloned() else { return };
        self.items.retain(|item| item.track != Track::Captions || item.media != media);
        for caption in captions {
            let id = self.new_id('i');
            let mut item = Item { id, track: Track::Captions, media: media.to_owned(), ..caption };
            item.keep_within(&file);
            self.items.push(item);
        }
        self.revision += 1;
    }
}

impl Item {
    /// A caption for these words.
    pub fn of_words(words: &[Word], until: u32, text: &Text, (at_once, light): (u8, Option<Color>)) -> Self {
        let from = words.first().map_or(0, |word| word.start);
        let said = words.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ");
        let caption = Caption {
            words: words.iter().map(|word| word.start.saturating_sub(from)).collect(),
            at_once,
            light,
            ..Caption::default()
        };
        Self {
            track: Track::Captions,
            from,
            length: until.saturating_sub(from).max(SHORTEST),
            text: Some(Text { words: said, ..text.clone() }),
            caption: Some(caption),
            ..Self::default()
        }
    }

    /// The caption was given other words. Those that stayed keep their time.
    pub(crate) fn say(&mut self, words: String) {
        let (Some(text), Some(caption)) = (&mut self.text, &mut self.caption) else { return };
        caption.words = retimed(&text.words, &caption.words, &words, self.length);
        text.words = words;
    }

    /// Another stretch of the file, with the words where they are said.
    pub(crate) fn stretch(&mut self, from: u32, length: u32) {
        if let Some(caption) = &mut self.caption {
            for word in &mut caption.words {
                *word = (self.from + *word).saturating_sub(from);
            }
        }
        (self.from, self.length) = (from, length);
    }

    /// Cuts a caption in two before this word.
    pub(crate) fn split_words(&self, word: usize) -> Option<(Self, Self)> {
        let (text, caption) = (self.text.as_ref()?, self.caption.as_ref()?);
        let places = places(&text.words);
        let said = *caption.words.get(word).filter(|_| word > 0 && word < places.len())?;
        let at = said.clamp(1, self.length.saturating_sub(1).max(1));
        let (mut first, mut second) = (self.clone(), self.clone());
        first.text.as_mut()?.words = part_of(&text.words, &places, &(0..word)).to_owned();
        first.caption.as_mut()?.words.truncate(word);
        first.length = at;
        second.text.as_mut()?.words = part_of(&text.words, &places, &(word..places.len())).to_owned();
        second.caption.as_mut()?.words.drain(..word);
        second.stretch_after(at);
        Some((first, second))
    }

    /// Leaves out the first pictures. The words are those that come after them already.
    fn stretch_after(&mut self, by: u32) {
        if let Some(caption) = &mut self.caption {
            for word in &mut caption.words {
                *word = word.saturating_sub(by);
            }
        }
        (self.from, self.length) = (self.from + by, self.length - by);
    }

    /// The word before which this picture of the caption cuts it. Each side gets at least one, when there are two.
    pub(crate) fn word_at(&self, picture: u32) -> usize {
        let words = self.caption.as_ref().map_or(&[][..], |caption| &caption.words);
        let before = words.iter().filter(|word| **word < picture).count();
        before.min(words.len().saturating_sub(1)).max(1)
    }

    /// Takes in the words of a caption that comes later in the same file.
    pub(crate) fn join(&mut self, next: &Self) {
        let end = (self.from + self.length).max(next.from + next.length);
        let from = self.from;
        if let (Some(text), Some(caption), Some(more), Some(times)) =
            (&mut self.text, &mut self.caption, &next.text, &next.caption)
        {
            text.words = format!("{} {}", text.words, more.words);
            caption.words.extend(times.words.iter().map(|word| (next.from + word).saturating_sub(from)));
        }
        self.length = end - from;
    }

    /// Puts the times of the words in order, one for each.
    pub(crate) fn tidy_words(&mut self) {
        let (Some(text), Some(caption)) = (&self.text, &mut self.caption) else { return };
        let count = text.words.split_whitespace().count();
        if caption.words.len() != count {
            caption.words = retimed("", &[], &text.words, self.length);
        }
        caption.at_once = caption.at_once.min(MOST_AT_ONCE);
        // every word gets at least one picture, when there are enough of them
        let mut least = 0;
        for word in &mut caption.words {
            *word = (*word).max(least);
            least = *word + 1;
        }
        let mut most = self.length;
        for word in caption.words.iter_mut().rev() {
            most = most.saturating_sub(1);
            *word = (*word).min(most);
        }
    }
}

/// How two spellings of a word are compared.
fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The times for other words. Those that are still there keep theirs, and new ones share the time around them.
fn retimed(old: &str, times: &[u32], new: &str, length: u32) -> Vec<u32> {
    let before: Vec<String> = old.split_whitespace().map(plain).take(times.len()).collect();
    let after: Vec<&str> = new.split_whitespace().collect();
    if before.len() == after.len() {
        return times.to_vec();
    }
    let now: Vec<String> = after.iter().map(|word| plain(word)).collect();
    // the longest row of words that are in both
    let mut longest = vec![vec![0_u32; now.len() + 1]; before.len() + 1];
    for i in (0..before.len()).rev() {
        for j in (0..now.len()).rev() {
            longest[i][j] =
                if before[i] == now[j] { longest[i + 1][j + 1] + 1 } else { longest[i + 1][j].max(longest[i][j + 1]) };
        }
    }
    let mut found: Vec<Option<u32>> = vec![None; now.len()];
    let (mut i, mut j) = (0, 0);
    while i < before.len() && j < now.len() {
        if before[i] == now[j] {
            found[j] = Some(times[i]);
            (i, j) = (i + 1, j + 1);
        } else if longest[i + 1][j] >= longest[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let size = |word: &str| u32::try_from(word.chars().count()).unwrap_or(1) + 1;
    let mut all = Vec::with_capacity(after.len());
    let mut at = 0;
    while at < after.len() {
        if let Some(time) = found[at] {
            all.push(time);
            at += 1;
            continue;
        }
        let next = (at..after.len()).find(|j| found[*j].is_some()).unwrap_or(after.len());
        let until = found.get(next).copied().flatten().unwrap_or(length);
        // the word before them gives some of its time, unless they are the first ones
        let first = at.saturating_sub(1);
        let from = all.last().copied().unwrap_or(0).min(until);
        let total: u32 = after[first..next].iter().map(|word| size(word)).sum();
        let mut done = if first < at { size(after[first]) } else { 0 };
        for word in &after[at..next] {
            all.push(from + (until - from) * done / total.max(1));
            done += size(word);
        }
        at = next;
    }
    all
}

/// The words that begin a sentence, where the recognizer wrote no full stops. Then only the capital tells, and names
/// have one too: a word that is also written small is no name, and neither is one that mostly follows a pause.
fn openings(words: &[Word]) -> Vec<bool> {
    let marks = words.iter().filter(|word| ends_sentence(&word.text)).count();
    if marks * UNMARKED >= words.len() {
        return vec![false; words.len()];
    }
    let bare = |word: &Word| word.text.trim_matches(|c: char| !c.is_alphanumeric()).to_owned();
    let is_capital = |word: &str| {
        let mut letters = word.chars();
        // all of it in capitals is a short name, as in USA
        letters.next().is_some_and(char::is_uppercase) && (word.chars().count() == 1 || letters.any(char::is_lowercase))
    };
    let gap = |i: usize| if i == 0 { PAUSE } else { words[i].start.saturating_sub(words[i - 1].end) };
    let spelled: Vec<String> = words.iter().map(bare).collect();
    let small: HashSet<&str> = spelled.iter().filter(|word| !is_capital(word)).map(String::as_str).collect();
    // how often each capital word is there, and how often after a pause
    let mut seen: HashMap<&str, (usize, usize)> = HashMap::new();
    for (i, word) in spelled.iter().enumerate().filter(|(_, word)| is_capital(word)) {
        let count = seen.entry(word).or_default();
        *count = (count.0 + 1, count.1 + usize::from(gap(i) >= PAUSE));
    }
    let opens = |(i, word): (usize, &String)| {
        let Some((all, paused)) = seen.get(word.as_str()) else { return false };
        let is_known = small.contains(word.to_lowercase().as_str()) || *all > 1 && paused * 2 >= *all;
        is_capital(word) && (is_known || *all == 1 && gap(i) >= BREATH)
    };
    spelled.iter().enumerate().map(opens).collect()
}

/// Puts words together into captions of about `longest` characters: a pause and the end of a sentence begin a new
/// one, and a long sentence is divided into even parts, after a comma when there is one nearby. The answer has the words
/// of each and the picture until which it is seen.
pub fn captions_of(words: &[Word], longest: usize) -> Vec<(&[Word], u32)> {
    let opens = openings(words);
    let mut phrases: Vec<Range<usize>> = Vec::new();
    let mut first = 0;
    for (i, word) in words.iter().enumerate() {
        let pauses = words.get(i + 1).is_none_or(|next| next.start.saturating_sub(word.end) >= PAUSE);
        if pauses || ends_sentence(&word.text) || opens.get(i + 1) == Some(&true) {
            phrases.push(first..i + 1);
            first = i + 1;
        }
    }
    let mut joined: Vec<Range<usize>> = Vec::new();
    for phrase in phrases {
        let Some(last) = joined.last_mut() else {
            joined.push(phrase);
            continue;
        };
        let (before, next) = (&words[last.end - 1], &words[phrase.start]);
        let gap = next.start.saturating_sub(before.end);
        let fits = size(&words[last.start..phrase.end]) <= longest;
        let lasts = |part: &Range<usize>| words[part.end - 1].end.saturating_sub(words[part.start].start);
        // many draw a breath after the first word of a sentence
        let is_first = last.len() == 1 && opens[last.start] && !ends_sentence(&before.text) && gap < WAIT;
        let is_hasty = lasts(last) < HASTY && gap < PAUSE && fits && !opens[phrase.start];
        // the last word of a sentence that somebody hesitated to say
        let is_left = phrase.len() == 1 && opens.get(phrase.end) == Some(&true) && !opens[phrase.start];
        let is_left = is_left && lasts(&phrase) < HASTY && gap < WAIT && fits && !ends_sentence(&before.text);
        if is_first || is_hasty || is_left {
            last.end = phrase.end;
        } else {
            joined.push(phrase);
        }
    }
    let parts: Vec<&[Word]> = joined.into_iter().flat_map(|phrase| divided(&words[phrase], longest)).collect();
    let until = |i: usize| {
        let end = parts[i].last().map_or(0, |word| word.end);
        match parts.get(i + 1).map(|next| next[0].start) {
            Some(next) if next <= end + CLOSE => next,
            _ => end + LINGER,
        }
    };
    (0..parts.len()).map(|i| (parts[i], until(i))).collect()
}

fn ends_sentence(word: &str) -> bool {
    word.trim_end_matches(['"', '”', '’', '\'', ')']).ends_with(['.', '?', '!', '…', '。', '？', '！'])
}

/// Characters of these words with the spaces between them.
fn size(words: &[Word]) -> usize {
    words.iter().map(|word| word.text.chars().count() + 1).sum::<usize>().saturating_sub(1)
}

#[expect(clippy::cast_precision_loss, reason = "lengths of short texts")]
fn divided(words: &[Word], longest: usize) -> Vec<&[Word]> {
    let whole = size(words);
    let count = whole.div_ceil(longest.max(1)).min(words.len()).max(1);
    let (mut parts, mut first) = (Vec::new(), 0);
    for part in 1..count {
        let wanted = whole as f64 * part as f64 / count as f64;
        // every part that follows needs a word too
        let ends = first + 1..=words.len() - (count - part);
        let off = |end: &usize| {
            let is_comma = words[end - 1].text.ends_with([',', ';', ':', '，', '、']);
            let is_breath = words.get(*end).is_some_and(|next| next.start.saturating_sub(words[end - 1].end) >= BREATH);
            let good = if is_comma {
                0.25
            } else if is_breath {
                0.1
            } else {
                0.0
            };
            (size(&words[..*end]) as f64 - wanted).abs() - longest as f64 * good
        };
        let end = ends.min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(first + 1);
        parts.push(&words[first..end]);
        first = end;
    }
    parts.push(&words[first..]);
    parts
}
