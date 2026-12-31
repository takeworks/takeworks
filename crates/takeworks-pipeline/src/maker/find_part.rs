//! Finds the part of a long online video the user wants, and downloads only that.

use std::{fmt::Write, fs, path::PathBuf, sync::LazyLock};

use regex::Regex;
use serde_json::{Value, json};
use takeworks_cut::Part;
use takeworks_sources::{YouTubeVideo, clip_name, join_clip};
use takeworks_video::{Origin, SourceLink};

use super::{Maker, choose::clock, plan::video_links, write_json};
use crate::{Error, Result, text::cut};

/// Seconds of the original that are downloaded for one short video, at most.
const MOST: f64 = 900.0;
/// Parts closer than this become one.
const NEAR: f64 = 45.0;

static CLOCK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b\d{1,2}(?::\d{2}){1,2}\b").unwrap());
static MINUTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?:phút|minute|min)\s*(?:thứ\s*)?(\d{1,3})").unwrap());

/// `1:02:03` or `63.5` in seconds.
fn seconds(text: &str) -> Option<f64> {
    text.trim().split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.parse::<f64>().ok()?))
}

/// Moments the user named, within the video.
fn moments(idea: &str, duration: f64) -> Vec<f64> {
    let clocks = CLOCK.find_iter(idea).filter_map(|found| seconds(found.as_str()));
    let small = idea.to_lowercase();
    let minutes = MINUTE.captures_iter(&small).filter_map(|found| found[1].parse::<f64>().ok()).map(|m| m * 60.0);
    clocks.chain(minutes).filter(|moment| *moment < duration).collect()
}

/// Captions in lines of a few words, each with its time.
pub(super) fn lines(words: &[(f64, String)], max: usize) -> Vec<(f64, String)> {
    let mut lines: Vec<Vec<&(f64, String)>> = Vec::new();
    for word in words {
        match lines.last_mut() {
            Some(line) if line.len() < max && word.0 - line[line.len() - 1].0 <= 4.0 => line.push(word),
            _ => lines.push(vec![word]),
        }
    }
    let text = |line: Vec<&(f64, String)>| line.iter().map(|(_, word)| word.as_str()).collect::<Vec<_>>().join(" ");
    lines.into_iter().map(|line| (line[0].0, text(line))).collect()
}

pub(super) fn with_clock(lines: &[(f64, String)]) -> String {
    lines.iter().map(|(at, text)| format!("[{}] {text}", clock(*at))).collect::<Vec<_>>().join("\n")
}

/// The stretches an agent marked, a little wider.
fn marked(answer: &Value, duration: f64) -> Vec<(f64, f64)> {
    let second = |value: &Value| value.as_f64().or_else(|| seconds(value.as_str()?));
    let stretch = |marked: &Value| {
        let (from, to) = (second(&marked[0])?, second(&marked[1])?);
        Some(((from - 3.0).max(0.0), (to + 3.0).min(duration)))
    };
    let all = answer["region"].as_array().into_iter().flatten().filter_map(stretch);
    all.filter(|(from, to)| to - from > 3.0).collect()
}

/// Joins stretches that are close, and leaves out what is too much to download. Whole seconds.
fn to_download(mut stretches: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    stretches.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for (from, to) in stretches {
        match joined.last_mut() {
            Some(last) if from - last.1 < NEAR => last.1 = last.1.max(to),
            _ => joined.push((from, to)),
        }
    }
    while joined.len() > 1 && joined.iter().map(|(from, to)| to - from).sum::<f64>() > MOST {
        joined.pop();
    }
    if let Some(first) = joined.first_mut() {
        first.1 = first.1.min(first.0 + MOST);
    }
    joined.into_iter().map(|(from, to)| (from.floor(), (to + 1.0).floor())).collect()
}

/// The folder of a downloaded part.
pub(super) fn part_folder(build: &std::path::Path, number: usize) -> PathBuf {
    build.join(format!("source-{number}"))
}

impl Maker {
    /// The parts of the original that were downloaded.
    pub(super) fn parts(&self) -> Vec<Part> {
        let part = |part: &takeworks_video::Part| Part { start: part.a, end: part.b, offset: part.offset };
        self.production.read(|video| video.parts.iter().map(part).collect())
    }

    /// Reads what is said in the video of the link, marks what is needed and downloads it.
    pub(super) async fn find_part(&self) -> Result<()> {
        let build = self.production.folder().join("build");
        fs::create_dir_all(&build)?;
        let idea = self.production.read(|video| video.idea.clone());
        let mut others = video_links(&idea).into_iter();
        let mut url = others.next().ok_or(Error::NotALink)?;
        self.production.step("Reading the YouTube transcript");
        let mut original = self.desk.reader.youtube(&self.shown_steps(), &url).await?;
        // a time after the end of this video belongs to another one they gave
        while moments(&idea, f64::INFINITY).iter().any(|moment| *moment >= original.duration) {
            let Some(other) = others.next() else { break };
            let read = self.desk.reader.youtube(&self.shown_steps(), &other).await?;
            if read.duration > original.duration {
                (url, original) = (other, read);
            }
        }
        self.production.change(|video| {
            video.origin = Some(Origin {
                url: url.clone(),
                name: original.title.clone(),
                channel: original.channel.clone(),
                duration: original.duration,
                is_free: original.creative_commons,
                language: Some(original.language.clone()).filter(|language| !language.is_empty()),
                ..Origin::default()
            });
            let title = format!("{} ({})", original.title, original.channel);
            video.sources = vec![SourceLink { url: url.clone(), title, ..SourceLink::default() }];
        });

        let moments = moments(&idea, original.duration);
        if original.words.is_empty() && original.duration > MOST && moments.is_empty() {
            return Err(Error::Refused(
                "This video is long and has no captions, so I couldn't find the part. Tell me which minutes to use",
            ));
        }
        let first = moments.iter().copied().reduce(f64::min);
        let last = moments.iter().copied().reduce(f64::max);
        let mut words = original.words.clone();
        if let (Some(first), Some(last)) = (first, last) {
            words.retain(|(at, _)| first - 90.0 <= *at && *at <= (last + 120.0).max(first + 1500.0));
        }
        let stretches = if words.is_empty() {
            let from = first.unwrap_or(0.0);
            let to = last.filter(|_| moments.len() > 1).map_or(from + 420.0, |last| last + 5.0);
            vec![((from - 5.0).max(0.0), to.min(original.duration))]
        } else {
            self.mark_stretches(&original, &words).await?
        };
        let parts = self.download(&url, &original, to_download(stretches)).await?;

        let is_inside = |at: f64| parts.iter().any(|part| (part.start..=part.end).contains(&at));
        words.retain(|(at, _)| is_inside(*at));
        write_json(&build.join("captions.json"), &words)?;
        self.production.change(|video| {
            let part = |part: &Part| takeworks_video::Part {
                a: part.start,
                b: part.end,
                offset: part.offset,
                ..Default::default()
            };
            video.parts = parts.iter().map(part).collect();
        });
        self.keep_in_footage(&url, &original, parts);
        Ok(())
    }

    /// The agent reads the captions and marks what the request needs.
    async fn mark_stretches(&self, original: &YouTubeVideo, words: &[(f64, String)]) -> Result<Vec<(f64, f64)>> {
        self.production.step("Finding the part you want");
        let request = self.full_request().await?;
        let prompt = format!(
            r#"The person wants a short video cut out of a long one. Their request:
<request>{request}</request>
Video: "{}", length {}. What is said, each line starts with its time (automatic captions, words may be wrong):
{}

Mark the regions of the original that hold enough material for this request. I will listen to them closely before cutting sentence by sentence.
- Read carefully to find where the part they need really starts and ENDS. If they only gave a start time, read on until the point is finished, even if the talk wanders in between.
- If someone later sums up exactly those points, mark that passage too.
- Make regions about 5 seconds wider than needed at each end. At most 4 regions, 15 minutes in total.
JSON: {{"region": [["48:00", "53:30"]], "cause": "one sentence"}}"#,
            original.title,
            clock(original.duration),
            cut(&with_clock(&lines(words, 16)), 260_000)
        );
        let answer = self.ask_carefully("1-part", &prompt).await?;
        // told to the next step, so that it never invents a reason for what is missing
        let reason = cut(answer["cause"].as_str().unwrap_or_default(), 600);
        self.production.change(|video| video.other.insert("why_parts".into(), json!(reason)));
        let stretches = marked(&answer, original.duration);
        if stretches.is_empty() {
            return Err(Error::Refused(
                "I couldn't find that part in the video. Describe it more closely or give me a start time",
            ));
        }
        Ok(stretches)
    }

    async fn download(&self, url: &str, original: &YouTubeVideo, stretches: Vec<(f64, f64)>) -> Result<Vec<Part>> {
        let build = self.production.folder().join("build");
        let mut parts = Vec::new();
        for (number, (start, end)) in stretches.into_iter().enumerate() {
            let mut line = String::from("Downloading ");
            let _ = write!(line, "{} to {}", clock(start), clock(end));
            self.production.step(&line);
            let folder = part_folder(&build, number);
            fs::create_dir_all(&folder)?;
            let links = (original.picture.clone(), original.sound.clone());
            let offset = self.desk.reader.download_part(&self.shown_steps(), url, links, (start, end), &folder).await?;
            parts.push(Part { start, end, offset });
        }
        Ok(parts)
    }

    /// The parts also show in Footage, at the level of this video, with where they came from. The cut never waits for
    /// this and never fails because of it.
    fn keep_in_footage(&self, url: &str, original: &YouTubeVideo, parts: Vec<Part>) {
        let (library, id, url) = (self.desk.library.clone(), self.production.id().to_owned(), url.to_owned());
        let build = self.production.folder().join("build");
        let title = original.title.clone();
        let channel = if original.channel.is_empty() { "Video" } else { &original.channel };
        let credit = format!("{channel} on YouTube");
        tokio::spawn(async move {
            for (number, part) in parts.into_iter().enumerate() {
                let kept = async {
                    let file = join_clip(&part_folder(&build, number), part.start, part.end, part.offset).await?;
                    let (library, name) = (library.clone(), clip_name(&title, part.start, part.end));
                    let (scope, credit, url) = (format!("video:{id}"), credit.clone(), url.clone());
                    let add = move || library.add_download(&file, &name, &scope, &credit, &url);
                    tokio::task::spawn_blocking(add).await.map_err(std::io::Error::other)??;
                    Ok::<_, Error>(())
                };
                if let Err(e) = kept.await {
                    takeworks_video::diagnostic!("{id}: a download was not added to Footage: {e}");
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_in_a_request_are_understood() {
        assert_eq!(moments("từ 48:00 đến 1:02:03, phút thứ 7", 9000.0), [2880.0, 3723.0, 420.0]);
        assert_eq!(moments("from 48:00", 60.0), [0.0; 0]);
        assert_eq!((seconds("1:30"), seconds("90.5"), seconds("soon")), (Some(90.0), Some(90.5), None));
    }

    #[test]
    fn close_stretches_become_one_download() {
        let answer = json!({"region": [["10:00", "10:30"], ["1:00", 80], ["2:00", "2:10"], ["x", "y"], ["0:01"], []]});
        let found = marked(&answer, 620.0);
        assert_eq!(found, [(597.0, 620.0), (57.0, 83.0), (117.0, 133.0)]);
        assert_eq!(to_download(found), [(57.0, 134.0), (597.0, 621.0)]);
        assert_eq!(to_download(vec![(0.0, 2000.0), (3000.0, 3100.0)]), [(0.0, 901.0)]);
    }

    /// The lines Python made of the same words.
    #[test]
    fn captions_become_lines() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../takeworks-cut/tests/fixtures/cuts.json")).unwrap();
        let words: Vec<(f64, String)> = serde_json::from_value(cases["lines"]["words"].clone()).unwrap();
        assert_eq!(serde_json::to_value(lines(&words, 4)).unwrap(), cases["lines"]["lines"]);
    }
}
