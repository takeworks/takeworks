//! One part of the long video, without its long silences.

use crate::{
    ClipPlan, Face, Kind, Scene, Word,
    text::{Face as Font, Fonts},
};

/// A word of a clip.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spoken {
    /// Seconds from the start of the clip.
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// Its number in the long video.
    pub number: usize,
}

/// Something worth remembering, and how long it stays.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Highlight {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub small: String,
}

/// Words that are on the screen together.
pub(crate) type Group = Vec<Spoken>;

/// One part of the long video, ready to be drawn.
#[derive(Debug, Clone)]
pub struct Clip {
    pub(crate) plan: ClipPlan,
    pub(crate) scene: Scene,
    /// The stretches of the long video that stay.
    pub(crate) ranges: Vec<(f64, f64)>,
    /// Seconds.
    pub(crate) duration: f64,
    pub(crate) words: Vec<Spoken>,
    /// Up to three words at a time.
    pub(crate) captions: Vec<Group>,
    pub(crate) highlights: Vec<Highlight>,
    /// Where the middle of the face is from left to right, ten times a second from the start of the first range.
    pub(crate) path: Vec<f64>,
    /// Where it is from top to bottom, all the time.
    pub(crate) face_y: f64,
    pub(crate) face_width: f64,
}

/// Steps of the path a second.
const PATH_STEP: f64 = 0.1;

impl Clip {
    /// Prepares a part whose plan has no [`mistakes`](crate::mistakes). `None`: it has some.
    pub fn new(plan: &ClipPlan, words: &[Word], scene: &Scene, fonts: &Fonts) -> Option<Self> {
        if !crate::mistakes(plan, words).is_empty() {
            return None;
        }
        let (first, last) = (plan.first, plan.last);
        let following = words.get(last + 1).map_or(scene.duration, |word| word.start);
        let end = (words[last].end + 0.35).min(following).min(scene.duration);
        let before = first.checked_sub(1).map_or(0.0, |n| words[n].end);
        let start = (words[first].start - 0.06).max(before);
        let mut ranges = vec![(start, end)];
        for two in words[first..=last].windows(2) {
            // breaths stay
            if two[1].start - two[0].end > 0.7 {
                if let Some(range) = ranges.last_mut() {
                    range.1 = two[0].end + 0.16;
                }
                ranges.push((two[1].start - 0.12, end));
            }
        }
        let duration = ranges.iter().map(|(from, to)| to - from).sum();
        let spoken: Vec<Spoken> = (first..=last)
            .map(|number| Spoken {
                start: moment(&ranges, words[number].start),
                end: moment(&ranges, words[number].end),
                text: plan.fixes.get(&number).unwrap_or(&words[number].text).clone(),
                number,
            })
            .collect();
        let starts: Vec<f64> = plan.items.iter().map(|item| spoken[item.at - first].start).collect();
        let highlights = plan.items.iter().enumerate().map(|(n, item)| Highlight {
            start: starts[n],
            end: (starts[n] + 3.2).min(starts.get(n + 1).copied().unwrap_or(duration + 1.0)),
            text: item.text.clone(),
            small: item.small.clone(),
        });

        let near = |face: &&Face| (start - 1.0..=end + 1.0).contains(&face.at);
        let mut faces: Vec<Face> = scene.faces.iter().filter(near).copied().collect();
        if faces.is_empty() {
            let side = scene.height * 0.26;
            let (left, top) = (scene.width / 2.0 - side / 2.0, scene.height * 0.22);
            faces.push(Face { at: start, left, top, width: side, height: side });
        }
        let steps = ((end + PATH_STEP - start) / PATH_STEP).ceil() as usize;
        let path = (0..steps).map(|step| smooth(&faces, start + step as f64 * PATH_STEP)).collect();
        let median = |of: fn(&Face) -> f64| crate::scene::percentile(faces.iter().map(of).collect(), 0.5);
        let size = if plan.kind == Kind::Numbers { 92.0 } else { 84.0 };
        Some(Self {
            captions: captions(&spoken, size, fonts),
            highlights: highlights.collect(),
            words: spoken,
            path,
            face_y: median(|face| face.top + face.height / 2.0),
            face_width: median(|face| face.width),
            plan: plan.clone(),
            scene: scene.clone(),
            ranges,
            duration,
        })
    }

    /// How long it is, in seconds.
    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Where the middle of the face is at a second of the long video, from left to right.
    pub(crate) fn face_x(&self, source: f64) -> f64 {
        let at = ((source - self.ranges[0].0) / PATH_STEP).clamp(0.0, (self.path.len() - 1) as f64);
        let before = self.path[at as usize];
        before + (self.path[(at as usize + 1).min(self.path.len() - 1)] - before) * at.fract()
    }

    /// When a word of the long video is said in the clip.
    pub(crate) fn said_at(&self, number: usize) -> f64 {
        self.words[number - self.plan.first].start
    }

    /// The highlight at this second.
    pub(crate) fn highlight(&self, at: f64) -> Option<&Highlight> {
        self.highlights.iter().find(|highlight| highlight.start <= at && at < highlight.end)
    }

    /// Whether the picture is a little larger at this second: it changes with every third caption.
    pub(crate) fn is_closer(&self, at: f64) -> bool {
        self.captions.iter().step_by(3).filter(|group| group[0].start <= at).count() % 2 == 0
    }

    /// The words in groups of at most this many letters. A group ends with a sentence, a comma or a pause.
    pub(crate) fn groups(&self, letters: usize) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for word in &self.words {
            if let Some(group) = groups.last_mut()
                && let Some(last) = group.last()
            {
                let length: usize = group.iter().map(|word| word.text.chars().count() + 1).sum();
                let is_full = length + word.text.chars().count() > letters;
                if !is_full && !last.text.ends_with(['.', '?', '!', ',', ';', ':']) && word.start - last.end <= 0.5 {
                    group.push(word.clone());
                    continue;
                }
            }
            groups.push(vec![word.clone()]);
        }
        groups
    }
}

/// The group on the screen at this second. It stays for `rest` seconds after its last word, or until the next one.
pub(crate) fn group_at(groups: &[Group], at: f64, rest: f64) -> Option<&Group> {
    groups.iter().enumerate().find_map(|(n, group)| {
        let next = groups.get(n + 1).map_or(f64::INFINITY, |next| next[0].start);
        (group[0].start <= at && at < (group.last()?.end + rest).min(next)).then_some(group)
    })
}

/// The words of a group in one line.
pub(crate) fn line(group: &[Spoken]) -> String {
    group.iter().map(|word| word.text.as_str()).collect::<Vec<_>>().join(" ")
}

/// A second of the long video, in the clip.
fn moment(ranges: &[(f64, f64)], source: f64) -> f64 {
    let mut before = 0.0;
    for &(from, to) in ranges {
        if source <= to {
            return before + (source - from).max(0.0);
        }
        before += to - from;
    }
    before
}

/// The middle of the face from left to right, calmed over about a second.
fn smooth(faces: &[Face], at: f64) -> f64 {
    let (mut sum, mut total) = (0.0, 0.0);
    for face in faces {
        let weight = (-((at - face.at) / 1.1).powi(2) / 2.0).exp() + 1e-9;
        sum += weight * (face.left + face.width / 2.0);
        total += weight;
    }
    sum / total
}

/// Without the punctuation at the end that a caption does not need.
pub(crate) fn bare(text: &str) -> &str {
    text.trim_end_matches([',', '.', ';', ':'])
}

fn captions(words: &[Spoken], size: f32, fonts: &Fonts) -> Vec<Group> {
    let mut captions: Vec<Group> = Vec::new();
    let (mut is_over, mut width) = (true, 0.0);
    for word in words {
        let caption = Spoken { text: bare(&word.text).to_owned(), ..word.clone() };
        let wide = fonts.width(Font::Bold, &format!("{}  ", caption.text), size);
        match captions.last_mut() {
            Some(group) if group.len() < 3 && !is_over && width + wide <= 900.0 => {
                group.push(caption);
                width += wide;
            }
            _ => {
                captions.push(vec![caption]);
                width = wide;
            }
        }
        is_over = word.text.ends_with([',', '.', ';', ':', '?', '!']);
    }
    captions
}
