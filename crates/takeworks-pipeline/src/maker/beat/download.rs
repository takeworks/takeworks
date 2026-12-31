//! Downloads multiple YouTube footage links in order for a beat montage.

use std::{collections::BTreeSet, fmt::Write, fs, path::Path};

use serde_json::Value;
use takeworks_library::{Library, Track};
use takeworks_sources::{YouTubeVideo, clip_name, join_clip};
use takeworks_video::{Origin, Part, SourceLink};

use super::{BeatPart, BeatSource};
use crate::{
    Error, Result,
    maker::{
        Maker,
        choose::clock,
        find_part::{lines, with_clock},
        plan::footage_links,
        write_json,
    },
    text::cut,
};

/// Videos at or under this length (5 minutes) are downloaded whole.
const SHORT_VIDEO_MAX: f64 = 300.0;
/// Maximum total seconds downloaded from a single long video (8 minutes).
const LONG_VIDEO_BUDGET: f64 = 480.0;
/// Regions closer than this in a long video are merged into one download.
const MERGE_NEAR: f64 = 35.0;

/// Folder under `build/` holding one downloaded part of one footage source.
pub(super) fn source_part_folder(build: &Path, source: usize, part: usize) -> std::path::PathBuf {
    build.join(format!("beat-src-{source}-{part}"))
}

/// Parses `1:02:03` or `63.5` into seconds.
fn parse_seconds(text: &str) -> Option<f64> {
    text.trim().split(':').try_fold(0.0, |all, part| Some(all * 60.0 + part.parse::<f64>().ok()?))
}

/// Merges overlapping/close stretches and caps total duration to `LONG_VIDEO_BUDGET`.
fn merge_regions(mut regions: Vec<(f64, f64)>, duration: f64) -> Vec<(f64, f64)> {
    regions.retain(|(a, b)| b - a >= 3.0);
    for (a, b) in &mut regions {
        *a = (*a - 3.0).max(0.0);
        *b = (*b + 3.0).min(duration);
    }
    regions.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut joined: Vec<(f64, f64)> = Vec::new();
    for (a, b) in regions {
        match joined.last_mut() {
            Some(last) if a - last.1 < MERGE_NEAR => last.1 = last.1.max(b),
            _ => joined.push((a, b)),
        }
    }
    while joined.len() > 1 && joined.iter().map(|(a, b)| b - a).sum::<f64>() > LONG_VIDEO_BUDGET {
        joined.pop();
    }
    if let Some(first) = joined.first_mut() {
        first.1 = first.1.min(first.0 + LONG_VIDEO_BUDGET);
    }
    joined.into_iter().map(|(a, b)| (a.floor(), (b + 1.0).ceil().min(duration))).collect()
}

/// Finds a library song explicitly named by the user in their prompt. Never guesses or auto-picks.
pub(super) fn find_named_track(library: &Library, request: &str) -> Result<Option<Track>> {
    let tracks = library.tracks()?;
    let lower = request.to_lowercase();
    let mut matches: Vec<Track> = tracks
        .into_iter()
        .filter(|track| {
            let name = track.name.trim().to_lowercase();
            let code = track.code.trim().to_lowercase();
            (name.chars().count() >= 3 && lower.contains(&name)) || (code.chars().count() >= 3 && lower.contains(&code))
        })
        .collect();
    // Prefer the longest exact title match if multiple tracks share a prefix.
    matches.sort_by_key(|track| std::cmp::Reverse(track.name.len()));
    Ok(matches.into_iter().next())
}

impl Maker {
    /// Downloads all footage links in order. Short videos are downloaded whole; long ones get the
    /// parts that matter. One dead link is reported and skipped when other links succeed.
    pub(in crate::maker) async fn download_footage(&self) -> Result<()> {
        let build = self.production.folder().join("build");
        fs::create_dir_all(&build)?;
        let _ = fs::remove_file(build.join("beat-catalog.json"));
        let idea = self.production.read(|video| video.idea.clone());
        let urls = footage_links(&idea);
        if urls.is_empty() {
            return Err(Error::NotALink);
        }

        // If the user named one of their library songs in the prompt (and didn't already attach one), bind it now.
        if self.production.read(|video| video.music.as_ref().and_then(|m| m.code.as_deref()).is_none()) {
            let request = self.full_request().await?;
            if let Some(track) = self.with_library(move |library| find_named_track(library, &request)).await? {
                self.production.change(|video| {
                    video.music =
                        Some(takeworks_video::MusicChoice { code: Some(track.code.clone()), ..Default::default() });
                });
            }
        }

        let mut sources: Vec<BeatSource> = Vec::new();
        let mut skipped: Vec<(String, String)> = Vec::new();
        let mut seen_urls: BTreeSet<String> = BTreeSet::new();

        for (url_idx, url) in urls.into_iter().enumerate() {
            if !seen_urls.insert(url.clone()) {
                continue;
            }
            if url_idx > 0 {
                // Brief pause between consecutive metadata fetches avoids transient rate limiting.
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            }
            let src_idx = sources.len();
            self.production.step(&format!("Reading footage link {}", src_idx + 1));
            let original = match self.desk.reader.youtube(&self.shown_steps(), &url).await {
                Ok(video) => video,
                Err(_) => {
                    tokio::time::sleep(std::time::Duration::from_secs(3)).await;
                    match self.desk.reader.youtube(&self.shown_steps(), &url).await {
                        Ok(video) => video,
                        Err(e) => {
                            skipped.push((url, cut(&e.to_string(), 160)));
                            continue;
                        }
                    }
                }
            };
            let stretches = if original.duration <= SHORT_VIDEO_MAX {
                vec![(0.0, original.duration)]
            } else {
                self.pick_long_regions(&original).await
            };

            let mut parts: Vec<BeatPart> = Vec::new();
            let mut failed_reason: Option<String> = None;
            for (part_idx, (start, end)) in stretches.into_iter().enumerate() {
                let mut label = String::new();
                let _ = write!(label, "Downloading {} ({} to {})", cut(&original.title, 36), clock(start), clock(end));
                self.production.step(&label);
                let folder = source_part_folder(&build, src_idx, part_idx);
                fs::create_dir_all(&folder)?;
                let links = (original.picture.clone(), original.sound.clone());
                match self.desk.reader.download_part(&self.shown_steps(), &url, links, (start, end), &folder).await {
                    Ok(offset) => parts.push(BeatPart {
                        index: part_idx,
                        folder: format!("beat-src-{src_idx}-{part_idx}"),
                        start,
                        end,
                        offset,
                    }),
                    Err(e) => {
                        failed_reason = Some(cut(&e.to_string(), 160));
                    }
                }
            }
            if parts.is_empty() {
                skipped.push((url, failed_reason.unwrap_or_else(|| "could not download video".into())));
                continue;
            }

            let source = BeatSource {
                index: src_idx,
                url: url.clone(),
                title: original.title.clone(),
                channel: original.channel.clone(),
                duration: original.duration,
                is_free: original.creative_commons,
                language: Some(original.language.clone()).filter(|l| !l.is_empty()),
                parts: parts.clone(),
            };
            self.keep_beat_in_footage(&source);
            sources.push(source);
        }

        if sources.is_empty() {
            let reason = skipped.into_iter().map(|(url, why)| format!("{url}: {why}")).collect::<Vec<_>>().join("; ");
            return Err(Error::Step(format!("None of the footage links could be downloaded: {reason}")));
        }

        write_json(&build.join("beat-sources.json"), &sources)?;
        let first = &sources[0];
        let all_parts: Vec<Part> = sources
            .iter()
            .flat_map(|s| &s.parts)
            .map(|p| Part { a: p.start, b: p.end, offset: p.offset, ..Part::default() })
            .collect();
        let source_links: Vec<SourceLink> = sources
            .iter()
            .map(|s| SourceLink {
                url: s.url.clone(),
                title: if s.channel.is_empty() { s.title.clone() } else { format!("{} ({})", s.title, s.channel) },
                ..SourceLink::default()
            })
            .collect();
        self.production.change(|video| {
            video.origin = Some(Origin {
                url: first.url.clone(),
                name: first.title.clone(),
                channel: first.channel.clone(),
                duration: first.duration,
                is_free: first.is_free,
                language: first.language.clone(),
                ..Origin::default()
            });
            video.sources = source_links;
            video.parts = all_parts;
        });

        if !skipped.is_empty() {
            let lines: Vec<String> = skipped.iter().map(|(u, why)| format!("- {u} ({why})")).collect();
            self.say(format!(
                "One or more links could not be downloaded, so I continued with the {} working link(s):\n{}",
                sources.len(),
                lines.join("\n")
            ));
        }
        Ok(())
    }

    /// Asks the agent which stretches of a long video matter for the montage; falls back to spread highlights.
    async fn pick_long_regions(&self, original: &YouTubeVideo) -> Vec<(f64, f64)> {
        if !original.words.is_empty() {
            self.production.step(&format!("Finding key moments in {}", cut(&original.title, 36)));
            if let Ok(request) = self.full_request().await {
                let transcript = cut(&with_clock(&lines(&original.words, 16)), 180_000);
                let prompt = format!(
                    r#"This YouTube video is long ({len}) and will be used as footage and/or original voice lines in a short beat-cut montage.
<request>{request}</request>
Video: "{title}" by {channel} ({len}).
Automatic captions with timestamps:
{transcript}

Pick the 2 to 4 stretches that contain the most iconic moments, action, and authentic radio/spoken lines needed for this story.
- Make each stretch 5 seconds wider on each end so full phrases are never clipped.
- Total across all stretches must stay under 8 minutes.
JSON: {{"region": [["9:30", "12:00"], ["13:05", "13:45"]], "cause": "one sentence"}}"#,
                    len = clock(original.duration),
                    title = original.title,
                    channel = original.channel,
                );
                if let Ok(answer) = self.ask_carefully("1-beat-part", &prompt).await {
                    let second = |v: &Value| v.as_f64().or_else(|| parse_seconds(v.as_str()?));
                    let parsed: Vec<(f64, f64)> = answer["region"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|item| Some((second(&item[0])?, second(&item[1])?)))
                        .collect();
                    let merged = merge_regions(parsed, original.duration);
                    if !merged.is_empty() {
                        return merged;
                    }
                }
            }
        }
        // Fallback when captions are absent or parsing failed: three 90-second slices across the video.
        let d = original.duration;
        let starts = [0.05 * d, 0.42 * d, 0.72 * d];
        merge_regions(starts.into_iter().map(|s| (s, (s + 90.0).min(d))).collect(), d)
    }

    /// Registers downloaded montage clips in Footage asynchronously with url, title and channel credit.
    fn keep_beat_in_footage(&self, source: &BeatSource) {
        let library = self.desk.library.clone();
        let id = self.production.id().to_owned();
        let build = self.production.folder().join("build");
        let source = source.clone();
        let channel = if source.channel.is_empty() { "Video".to_owned() } else { source.channel.clone() };
        let credit = format!("{channel} on YouTube");
        tokio::spawn(async move {
            for part in &source.parts {
                let kept = async {
                    let folder = build.join(&part.folder);
                    let file = join_clip(&folder, part.start, part.end, part.offset).await?;
                    let (library, name) = (library.clone(), clip_name(&source.title, part.start, part.end));
                    let (scope, credit, url) = (format!("video:{id}"), credit.clone(), source.url.clone());
                    let add = move || library.add_download(&file, &name, &scope, &credit, &url);
                    tokio::task::spawn_blocking(add).await.map_err(std::io::Error::other)??;
                    Ok::<_, Error>(())
                };
                if let Err(e) = kept.await {
                    takeworks_video::diagnostic!("{id}: a montage clip was not added to Footage: {e}");
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_regions_merge_and_cap_to_budget() {
        let merged = merge_regions(vec![(60.0, 90.0), (105.0, 140.0), (600.0, 660.0)], 1200.0);
        assert_eq!(merged, [(57.0, 144.0), (597.0, 664.0)]);
        let capped = merge_regions(vec![(0.0, 400.0), (500.0, 800.0)], 1000.0);
        assert_eq!(capped.len(), 1);
        assert!(capped[0].1 - capped[0].0 <= LONG_VIDEO_BUDGET + 2.0);
    }
}
