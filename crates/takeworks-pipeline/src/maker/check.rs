//! Photographs the page, looks for mistakes, and lets the agent put them right.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(test)]
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use takeworks_programs::{Run, arguments};
use takeworks_sound::{Effect, PageSounds};
use takeworks_video::{Scene, Video, spoken_numbers};

use super::{
    Maker, lines,
    voice::{listenable, read_json},
};
use crate::{Error, Result, production::json_of, templates::what_a_video_shows, text::counted, work::busy};

/// Problems the agent is told about at once.
const MOST_PROBLEMS: usize = 30;
/// Problems the user sees.
const MOST_SHOWN: usize = 12;
/// Photos of the whole video.
const MOST_MOMENTS: usize = 24;
/// The licence of the satellite pictures asks for this line.
const IMAGERY_CREDIT: &str = "NASA Blue Marble";

/// What the camera saw.
#[derive(Debug, Default, Deserialize)]
pub(super) struct Shots {
    #[serde(skip)]
    folder: PathBuf,
    /// What is wrong.
    #[serde(default)]
    pub(super) problems: Vec<String>,
    /// The scenes of the page.
    #[serde(default)]
    pub(super) scenes: Vec<Scene>,
    #[serde(default)]
    text: Vec<Shown>,
}

/// Words on the screen.
#[derive(Debug, Deserialize)]
struct Shown {
    #[serde(rename = "s")]
    text: String,
    #[serde(rename = "t")]
    second: Value,
}

impl Shots {
    /// Whether some photos in this folder show footage of another moment, or none.
    pub(super) fn is_footage_late(folder: &Path) -> Result<bool> {
        let shots: Self = read_json(&folder.join("check.json"))?;
        Ok(shots.problems.iter().any(|p| p.starts_with(LATE_FOOTAGE)))
    }

    /// The photos whose name starts with `prefix`, in order.
    pub(super) fn photos(&self, prefix: &str) -> Result<Vec<PathBuf>> {
        photos(&self.folder, prefix)
    }

    /// The scenes with the names of their photos.
    pub(super) fn pictured(self) -> Vec<Scene> {
        let scenes = self.scenes.into_iter().enumerate();
        scenes.map(|(i, scene)| Scene { picture: format!("s-c{i:02}.jpg"), ..scene }).collect()
    }
}

pub(super) fn photos(folder: &Path, prefix: &str) -> Result<Vec<PathBuf>> {
    let is_photo = |name: &str| name.starts_with(prefix) && name.ends_with(".jpg");
    let files = fs::read_dir(folder)?.flatten().filter(|file| is_photo(&file.file_name().to_string_lossy()));
    let mut files: Vec<_> = files.map(|file| file.path()).collect();
    files.sort();
    Ok(files)
}

/// Two moments of every sentence, or spread chapter + end moments for a beat montage.
pub(super) fn moments(video: &Video) -> Vec<f64> {
    if video.is_beat {
        let mut pts: Vec<f64> = video.sentences.iter().map(|s| s.start + (s.end - s.start) * 0.5).collect();
        if let Some(narration) = &video.narration {
            for scene in &narration.scenes {
                if let (Some(a), Some(b)) =
                    (scene.other.get("start").and_then(Value::as_f64), scene.other.get("end").and_then(Value::as_f64))
                {
                    pts.push(a + (b - a) * 0.5);
                }
            }
        }
        if video.duration > 1.5 {
            pts.push((video.duration - 1.0).max(0.5));
        }
        if pts.is_empty() && video.duration > 0.5 {
            pts.push(video.duration * 0.5);
        }
        pts.sort_by(f64::total_cmp);
        pts.dedup_by(|a, b| (*a - *b).abs() < 0.35);
        pts.truncate(MOST_MOMENTS);
        return pts;
    }
    let sentences = video.sentences.iter();
    let moments = sentences.flat_map(|s| [0.3, 0.85].map(|part| s.start + (s.end - s.start) * part));
    moments.take(MOST_MOMENTS).collect()
}

pub(super) fn seconds(moments: &[f64]) -> String {
    moments.iter().map(|moment| format!("{moment:.2}")).collect::<Vec<_>>().join(",")
}

/// What the recorder says when a page hung twice in one run.
const PAGE_HUNG: &str = "the page stopped answering";

/// The page runs longer than the video: one clear problem naming both lengths. `None`: they agree.
fn page_length_problem(page_end: f64, duration: f64) -> Option<String> {
    (page_end > duration + 0.1).then(|| {
        format!(
            "the page is {page_end:.1} seconds long but the video is {duration:.1} seconds long; the rest is not recorded. Ask for a {page_end:.1} second video, or make the page end at {duration:.1} seconds"
        )
    })
}
/// How the recorder begins when the footage in a photo is not that of its moment. The page is fine.
const LATE_FOOTAGE: &str = "the footage did not come in time";

impl Maker {
    /// Photographs the page at these moments and in the middle of every scene, and lists what is wrong.
    pub(super) async fn look(&self, video: Video, moments: Vec<f64>) -> Result<Shots> {
        let (desk, folder) = (self.desk.clone(), self.production.folder());
        busy(move |stop| {
            let program = desk.camera.program(stop)?.ok_or(Error::NoCamera)?;
            let (fresh, shots) = (folder.join("pictures.part"), folder.join("shots"));
            let settings = desk.camera.settings(video.frame(), video.has_safe_zone());
            // the web view hangs once in a while: start over soon instead of waiting it out
            let first = Duration::from_secs_f64(60.0 + video.duration.max(0.0) * 0.5);
            for patience in [first, Duration::from_secs(180)] {
                remove_folder(&fresh)?;
                let words =
                    arguments!["inspect", folder.join("web"), &fresh, video.duration.to_string(), seconds(&moments)];
                let run = Run::new(&program, words).environment(settings.clone()).patience(patience);
                match run.wait(stop) {
                    Ok(_) => break,
                    Err(takeworks_programs::Error::TooSlow(_)) if patience == first => {}
                    Err(takeworks_programs::Error::Failed { reason, .. })
                        if patience == first && reason.contains(PAGE_HUNG) => {}
                    Err(takeworks_programs::Error::Failed { reason, .. }) => return Err(Error::NoPhotos(reason)),
                    Err(e) => return Err(e.into()),
                }
            }
            remove_folder(&shots)?;
            fs::rename(&fresh, &shots)?;
            let mut seen: Shots = read_json(&shots.join("check.json"))?;
            seen.folder = shots;
            let page = fs::read_to_string(folder.join("web/index.html"))?;
            let sounds = PageSounds::read(&page, video.duration, &folder.join("build"), &desk.places.sound_effects()?);
            let mut problems = strange_numbers(&video, &seen.text);
            // a page that runs longer than the video is one problem, not one for every sound after its end
            let page_end = seen.scenes.iter().map(|scene| scene.b).fold(0.0_f64, f64::max);
            match page_length_problem(page_end, video.duration) {
                Some(problem) => {
                    problems.push(problem);
                    problems
                        .extend(sounds.problems.into_iter().filter(|problem| !problem.contains("outside the video")));
                }
                None => problems.extend(sounds.problems),
            }
            problems.append(&mut seen.problems);
            seen.problems = problems;
            Ok(seen)
        })
        .await
    }

    async fn look_at_all(&self) -> Result<Shots> {
        let video = self.video();
        let moments = moments(&video);
        self.look(video, moments).await
    }

    /// Checks every scene and lets the agent fix what is wrong, once.
    pub(super) async fn check(&self) -> Result<()> {
        self.attach_edits()?;
        self.production.change(|video| video.new_edits = false);
        if self.production.read(|video| video.is_cut || video.is_beat) {
            return self.check_cut().await;
        }
        self.production.step("Capturing and checking each scene");
        let mut shots = self.look_at_all().await?;
        let wrong: Vec<_> = shots.problems.iter().filter(|p| !p.starts_with(LATE_FOOTAGE)).cloned().collect();
        if !wrong.is_empty() {
            self.production.step(&format!("Agent fixing {} found", counted(wrong.len(), "problem")));
            self.keep_version()?;
            self.work_on_page(fixing(&wrong), false).await?;
            self.production.step("Checking again");
            shots = self.look_at_all().await?;
        }
        let left = shots.problems.iter().take(MOST_SHOWN).cloned().collect();
        let scenes = shots.pictured();
        self.production.change(|video| (video.scenes, video.remaining_issues) = (scenes, left));
        self.mix_effects().await?;
        self.follow_page().await?;
        self.report_footage().await;
        self.lend_pictures().await;
        Ok(())
    }

    /// A cut only gets its photos. The words are those of the people in it, so numbers and wording are fine.
    pub(super) async fn check_cut(&self) -> Result<()> {
        self.attach_edits()?;
        self.production.change(|video| video.new_edits = false);
        self.production.step("Capturing each scene");
        let shots = self.look_at_all().await?;
        if let Some(broken) = shots.problems.iter().find(|p| p.contains("code error") || p.contains("missing file")) {
            return Err(Error::BrokenPage(crate::text::cut(broken, 160)));
        }
        let scenes = shots.pictured();
        self.production.change(|video| (video.scenes, video.remaining_issues) = (scenes, Vec::new()));
        self.follow_page().await?;
        self.report_footage().await;
        Ok(())
    }

    /// New photos after edits by hand. What the user set is not judged.
    pub(super) async fn retake_photos(&self) -> Result<()> {
        self.production.step("Refreshing scene previews");
        self.attach_edits()?;
        let scenes = self.look_at_all().await?.pictured();
        self.production.change(|video| {
            if scenes.len() == video.scenes.len() {
                video.scenes = scenes;
            }
            video.new_edits = false;
        });
        self.follow_page().await?;
        self.report_footage().await;
        Ok(())
    }

    /// Mixes again when the list of effects in the page or the voice changed.
    pub(super) async fn mix_effects(&self) -> Result<()> {
        let folder = self.production.folder();
        let build = folder.join("build");
        // a cut has a mixer of its own
        if folder.join("plan.json").exists() || !build.join("voice.wav").is_file() {
            return Ok(());
        }
        let page = fs::read_to_string(folder.join("web/index.html"))?;
        let catalogue = self.desk.places.sound_effects()?;
        let (duration, before) = self.production.read(|video| (video.duration, video.sound_code.clone()));
        let sounds = PageSounds::read(&page, duration, &build, &catalogue).sounds;
        let voice = fs::metadata(build.join("voice.wav"))?;
        let changed = voice.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let code =
            format!("{:x}", Sha256::digest(json!([sounds, duration, voice.len(), changed.to_string()]).to_string()));
        let code = code[..12].to_owned();
        // older videos without effects keep the sound they have
        if before.as_ref() == Some(&code) || sounds.is_empty() && before.is_none() {
            return Ok(());
        }
        self.production.step(if sounds.is_empty() { "Remixing audio" } else { "Mixing sound effects" });
        fs::write(build.join("effects.json"), json!(sounds).to_string())?;
        self.mix().await?;
        busy(move |stop| listenable(&folder, stop)).await?;
        self.production.change(|video| {
            video.sound_effects = sounds.iter().map(|effect| described(effect, video, &catalogue)).collect();
            video.sound_code = Some(code);
        });
        Ok(())
    }

    /// A template without demo pictures gets some of this video.
    async fn lend_pictures(&self) {
        let (video, videos) = (self.video(), self.desk.videos.clone());
        let count = video.scenes.len();
        if count < 3 {
            return;
        }
        let lent = self.with_library(move |library| {
            let shown = what_a_video_shows(&videos, &video).pictures;
            let pictures: Vec<_> = [0, count / 2, count - 2].iter().filter_map(|&scene| shown[scene].clone()).collect();
            for template in video.templates.iter().filter(|template| !template.look.is_empty()) {
                library.lend_demo_pictures(&template.slug, &pictures)?;
            }
            Ok(())
        });
        if let Err(e) = lent.await {
            takeworks_video::diagnostic!("{}: no demo pictures: {e}", self.production.id());
        }
    }
}

/// What the agent is asked to fix.
fn fixing(problems: &[String]) -> String {
    let never_ran = problems.iter().any(|problem| {
        problem.starts_with("window.__timelines is missing")
            || problem.starts_with("code error") && !problem.starts_with("code error while drawing")
    });
    let look_first = if never_ran {
        "\n\nThe code has never run, so you have not seen your own pictures. Make it run, then do the whole review as first instructed: photos across the video, look at every frame, redraw what is not good, photograph again."
    } else {
        ""
    };
    format!(
        "The app checked the current version and found the following. Fix all of it in index.html; skip anything reported by mistake (for example words still flying into the frame). Do not remove anything the person asked for. A number the narration does not say must go, unless it is counting up to the number that is said.{}{look_first}",
        lines(problems.iter().take(MOST_PROBLEMS))
    )
}

/// Everything the user typed. Numbers from there may be on the screen.
fn typed_words(video: &Video) -> String {
    let mut words = vec![video.idea.as_str()];
    words.extend(video.instructions.iter().map(String::as_str));
    for message in video.messages.iter().filter(|message| message.from_user.0) {
        words.push(&message.text);
        words.extend(message.notes.iter().map(|note| note.text.as_str()));
    }
    let edits = json_of(&video.manual_edits);
    let edited = edits.as_array().into_iter().flatten().filter_map(|edit| edit["t"].as_str());
    words.into_iter().chain(edited).collect::<Vec<_>>().join(" ")
}

fn numbers(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_ascii_digit()).filter(|number| !number.is_empty())
}

/// Numbers on the screen that nobody says.
fn strange_numbers(video: &Video, shown: &[Shown]) -> Vec<String> {
    let mut known: BTreeSet<String> = spoken_numbers(&video.script.join(" "), video.language());
    known.extend(numbers(&typed_words(video)).map(str::to_owned));
    let mut told: HashMap<(String, String), ()> = HashMap::new();
    let mut problems = Vec::new();
    for words in shown.iter().filter(|words| !words.text.contains(IMAGERY_CREDIT)) {
        for number in numbers(&words.text).filter(|number| !known.contains(*number)) {
            let place = crate::text::cut(&words.text, 40);
            if told.insert((number.to_owned(), place.clone()), ()).is_none() {
                problems.push(format!("number {number} in \"{place}\" ({} s) is not in the script", words.second));
            }
        }
    }
    problems
}

/// An effect with what the interface shows about it.
fn described(effect: &Effect, video: &Video, catalogue: &takeworks_sound::Catalogue) -> Value {
    let mut told = json_of(effect);
    let more = match effect {
        Effect::Shipped { name, .. } => catalogue.get(name).map_or(
            json!({}),
            |sound| json!({"duration": sound.duration, "peak_at": sound.peak_at, "about": sound.about}),
        ),
        Effect::Clip { clip, .. } => {
            let own = video.footage.iter().find(|own| own.clip == *clip);
            let seconds = own.and_then(|own| own.seconds).unwrap_or(1.0);
            let about = own.map_or(clip.as_str(), |own| own.name.as_str());
            json!({"name": clip, "duration": seconds, "peak_at": 0, "about": about})
        }
    };
    if let (Value::Object(told), Value::Object(more)) = (&mut told, more) {
        told.extend(more);
    }
    told
}

/// Removes a folder that may not be there.
pub(super) fn remove_folder(folder: &Path) -> Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Moments that stand still or are black, in what ffmpeg prints about a video.
#[cfg(test)]
fn still_moments(printed: &str) -> Vec<String> {
    let found = Regex::new(r"(freeze|black)_start:\s*([\d.]+)").expect("the pattern is right");
    let told = found.captures_iter(printed).filter_map(|found| {
        let second: f64 = found[2].parse().ok()?;
        Some(format!("{} at {second:.1} s", if &found[1] == "freeze" { "frozen" } else { "black" }))
    });
    told.collect()
}

#[cfg(test)]
mod tests {
    use takeworks_video::{Message, Sentence, Truthy};

    use super::*;

    #[test]
    fn only_numbers_nobody_said_are_strange() {
        let user = Message { text: "show 77 somewhere".into(), from_user: Truthy(true), ..Message::default() };
        let agent = Message { text: "I wrote 55".into(), ..Message::default() };
        let video = Video {
            language: Some("en".into()),
            script: vec!["It has 12 legs.".into()],
            messages: vec![user, agent],
            ..Video::default()
        };
        let shown = |text: &str| Shown { text: text.into(), second: json!(2.5) };
        let seen = [shown("12 legs"), shown("77"), shown("55 km"), shown("55 km"), shown("NASA Blue Marble 2004")];
        assert_eq!(strange_numbers(&video, &seen), ["number 55 in \"55 km\" (2.5 s) is not in the script"]);
    }

    #[test]
    fn a_page_longer_than_its_video_is_one_problem_with_both_lengths() {
        let problem = page_length_problem(36.0, 17.28).expect("a mismatch");
        assert!(problem.contains("36.0") && problem.contains("17.3"), "{problem}");
        assert!(page_length_problem(17.2, 17.28).is_none(), "a moment of rounding is not a mismatch");
        assert!(page_length_problem(10.0, 10.0).is_none());
    }

    #[test]
    fn a_page_that_never_ran_gets_a_whole_review() {
        let told = |problem: &str| fixing(&[problem.to_owned()]).contains("never run");
        assert!(told("code error: x is not defined") && told("window.__timelines is missing"));
        assert!(!told("code error while drawing: x") && !told("chữ bị cắt"));
    }

    #[test]
    fn two_photos_for_each_sentence() {
        let sentence = |start: f64| Sentence { start, end: start + 1.0, ..Sentence::default() };
        let video = Video { sentences: vec![sentence(0.0), sentence(2.0)], ..Video::default() };
        assert_eq!(seconds(&moments(&video)), "0.30,0.85,2.30,2.85");
        let video = Video { sentences: vec![sentence(0.0); 40], ..Video::default() };
        assert_eq!(moments(&video).len(), MOST_MOMENTS);
    }

    #[test]
    fn still_and_black_moments_are_found() {
        let printed = "[freezedetect] lavfi.freezedetect.freeze_start: 3.36\n[blackdetect] black_start:0 black_end:1";
        assert_eq!(still_moments(printed), ["frozen at 3.4 s", "black at 0.0 s"]);
    }
}
