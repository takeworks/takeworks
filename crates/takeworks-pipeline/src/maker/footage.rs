//! The user's own files in a video.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;
use serde_json::Value;
use takeworks_library::{Footage, FootageKind, Library, LinkedFolder};
use takeworks_media::{contact_sheet, file_sheet, use_footage};
use takeworks_page::{moments_of_clip, parse_page};
use takeworks_prompts::{FOOTAGE_RULES, choose_footage, place_clip};
use takeworks_sound::{Effect, PageSounds};
use takeworks_video::{FootageReport, SeenFile, UnusedFile, UsedFile, UsedFolder, Video};

use super::{Maker, place};
use crate::{Result, answer, crew::Turn, text::cut, work::busy};

/// Files named with `@` that are made ready at once.
const MOST: usize = 6;
/// Files taken from each folder named with `@`, unless a template asks for more.
const MOST_CHOSEN: usize = 6;
/// Files of a folder that are shown when choosing.
const MOST_OFFERED: usize = 64;
/// Seconds of a file that are made ready.
const LONGEST: f64 = 60.0;

const LEAVING_OUT: &str = "Use every file they named. If one really does not fit or cannot be used, leave it out and end your answer with a line for each: LEFT OUT \"its name\": why, in one short sentence in the language you talk to them in.";

static LEFT_OUT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?m)^[\s*-]*LEFT OUT[*\s]*["“]([^"”\n]+)["”][*\s]*:[*\s]*(.+?)\s*$"#).unwrap());

/// Takes the lines about files that were left out off an answer.
pub(super) fn take_left_out(answer: &str) -> (String, BTreeMap<String, String>) {
    let reasons = LEFT_OUT.captures_iter(answer).map(|line| (simple(&line[1]), line[2].to_owned())).collect();
    (LEFT_OUT.replace_all(answer, "").trim().to_owned(), reasons)
}

/// Names are compared without their extension, because people and agents leave it off.
fn simple(name: &str) -> String {
    let name = name.trim().trim_start_matches('@').to_lowercase();
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() && takeworks_library::is_footage(&name) => stem.to_owned(),
        _ => name,
    }
}

/// Everything the user wrote about this video.
fn written(video: &Video) -> String {
    let messages = video.messages.iter().filter(|message| message.from_user.0).map(|message| message.text.as_str());
    std::iter::once(video.shown_idea()).chain(messages).collect::<Vec<_>>().join("\n")
}

/// Files with a date first, oldest first.
fn when(taken: &str) -> (bool, String) {
    (taken.is_empty(), taken.to_owned())
}

fn by_time(files: &mut [Footage]) {
    files.sort_by_cached_key(|file| (when(file.taken.as_deref().unwrap_or_default()), file.file.clone()));
}

fn spread(files: Vec<Footage>, most: usize) -> Vec<Footage> {
    let all = files.len();
    if all <= most {
        return files;
    }
    (0..most).map(|i| files[i * all / most].clone()).collect()
}

impl Maker {
    /// Makes every file named with `@` ready, and the best ones of a folder named with `@`. The answer says how to
    /// place them, empty when none is named. `again`: choose from a folder also when some of it is ready.
    pub(super) async fn prepare_footage(&self, text: &str, again: bool) -> Result<String> {
        if !text.contains('@') {
            return Ok(String::new());
        }
        let (library, video, words) = (self.desk.library.clone(), self.video(), text.to_owned());
        let named = busy(move |_| {
            library.scan_folders()?;
            Ok(library.mentioned(place(&video), &words)?)
        })
        .await?;
        let mut files: Vec<Footage> = named.files.into_iter().take(MOST).collect();
        for folder in &named.folders {
            for file in self.choose_from(folder, text, again).await? {
                if !files.iter().any(|other| other.id == file.id) {
                    files.push(file);
                }
            }
        }

        let (desk, mut video, folder) = (self.desk.clone(), self.video(), self.production.folder());
        let (lines, clips, unusable) = busy(move |stop| {
            let scripts = desk.places.assets.join("page");
            let mut lines = Vec::new();
            let mut unusable = BTreeMap::new();
            for footage in &files {
                let source = desk.library.footage_file(footage);
                let ready = video.footage.iter().find(|clip| clip.id == footage.id).cloned();
                let clip = match ready {
                    Some(clip) => clip,
                    None => {
                        let end = footage.seconds.filter(|s| *s > 0.0).unwrap_or(LONGEST).min(LONGEST);
                        let used = (folder.as_path(), video.footage.as_slice());
                        match use_footage(footage, &source, (0.0, Some(end)), used, &scripts, stop) {
                            Ok(clip) => {
                                video.footage.retain(|other| other.clip != clip.clip);
                                video.footage.push(clip.clone());
                                clip
                            }
                            Err(e) if e.is_for_user() => {
                                lines.push(format!("- \"{}\" could not be used: {e}", footage.name));
                                unusable.insert(simple(&footage.name), e.to_string());
                                continue;
                            }
                            Err(e) => return Err(e.into()),
                        }
                    }
                };
                let mut line = format!("- {}", place_clip(&clip));
                if let Some(seen) = video.seen_footage.iter().find(|seen| seen.id == footage.id) {
                    let taken = if seen.taken.is_empty() { "" } else { ", taken " };
                    line += &format!(" It shows: {}{taken}{}.", seen.shows, seen.taken);
                }
                // the copy goes on working when the original is on a drive that is gone
                if footage.kind == FootageKind::Video && source.is_file() {
                    let look = format!("clips/{}-look.jpg", clip.clip);
                    let from = clip.from.unwrap_or_default();
                    let part = (from, clip.seconds.map(|seconds| from + seconds));
                    contact_sheet(footage, &source, part, &folder.join("web").join(&look), stop)?;
                    line +=
                        &format!(" Open {look} first to see what happens in it (times are from the original file).");
                }
                lines.push(line);
            }
            Ok((lines, video.footage, unusable))
        })
        .await?;
        self.production.change(|video| {
            video.footage = clips;
            video.left_out.extend(unusable);
        });
        let mut told = String::new();
        if !lines.is_empty() {
            told = format!("\n\nFILES THE PERSON NAMED WITH @\n{}\n{FOOTAGE_RULES} {LEAVING_OUT}", lines.join("\n"));
        }
        if !named.folders.is_empty() {
            let names: Vec<String> = named.folders.iter().map(|folder| format!("\"{}\"", folder.name)).collect();
            told += &format!(
                "\nSome of these were chosen for you from the folder {}. Of those, use only the ones that fit.",
                names.join(" and ")
            );
        }
        if !named.missing.is_empty() {
            told += &format!(
                "\n\nThey named the folder {}, but it is not on this computer now. Do not invent what is in it, and tell them it was not found.",
                named.missing.join(", ")
            );
        }
        Ok(told)
    }

    /// The most files of one folder: what the templates of this video ask for.
    async fn most_chosen(&self) -> Result<usize> {
        self.with_studio(|studio, video| {
            let asked = video.templates.iter().filter_map(|used| studio.template(&used.slug)?.files);
            Ok(asked.max().unwrap_or(MOST_CHOSEN))
        })
        .await
    }

    /// Chooses from the folders the user named before the narration is written, so that it tells what is on screen.
    pub(super) async fn look_at_folders(&self) -> Result<()> {
        let text = self.production.read(|video| video.shown_idea().to_owned());
        if !text.contains('@') {
            return Ok(());
        }
        let (library, video, words) = (self.desk.library.clone(), self.video(), text.clone());
        let named = busy(move |_| {
            library.scan_folders()?;
            Ok(library.mentioned(place(&video), &words)?)
        });
        for folder in &named.await?.folders {
            self.choose_from(folder, &text, false).await?;
        }
        Ok(())
    }

    /// The agent looks through a folder and takes what fits, oldest first.
    async fn choose_from(&self, folder: &LinkedFolder, text: &str, again: bool) -> Result<Vec<Footage>> {
        let (library, video, id) = (self.desk.library.clone(), self.video(), folder.id.clone());
        let files = busy(move |_| {
            let mut files = library.footage_for(place(&video))?;
            files.retain(|file| file.folder == id);
            by_time(&mut files);
            Ok(files)
        })
        .await?;
        let most = self.most_chosen().await?;
        let ready: BTreeSet<String> = self.production.read(|video| {
            let seen = video.seen_footage.iter().map(|file| file.id.clone());
            video.footage.iter().map(|clip| clip.id.clone()).chain(seen).collect()
        });
        if !again && files.iter().any(|file| ready.contains(&file.id)) {
            return Ok(files.into_iter().filter(|file| ready.contains(&file.id)).take(most).collect());
        }
        if files.is_empty() {
            return Ok(files);
        }
        self.production.step("Looking through the folder");
        let offered = spread(files, MOST_OFFERED);
        let library = self.desk.library.clone();
        let shown = offered.clone();
        let sheet = busy(move |_| {
            let sheet = tempfile::tempdir()?;
            let pictures: Vec<PathBuf> =
                shown.iter().map(|file| library.drawn_thumbnail(file)).collect::<takeworks_library::Result<_>>()?;
            file_sheet(&pictures, &sheet.path().join("files.jpg"))?;
            Ok(sheet)
        })
        .await?;
        let script = self.production.read(|video| video.script.join(" "));
        let prompt = choose_footage(&folder.name, &offered, text, &script, most);
        let turn = Turn {
            effort: "low".into(),
            folder: Some(sheet.path().to_owned()),
            patience: Duration::from_secs(180),
            ..Turn::new(self.agent()?)
        };
        // without an answer the first ones are taken
        let said = self.turn(turn, &prompt, None, &takeworks_agent::turn::Inbox::default(), &mut |_| ()).await;
        let said = said.ok().and_then(|said| answer::object(&said.text)).unwrap_or_default();
        let numbers = said.get("files").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut chosen: Vec<Footage> = Vec::new();
        let mut shows = BTreeMap::new();
        for said in numbers {
            let number = said.as_u64().or_else(|| said["number"].as_u64());
            let number = number.and_then(|number| usize::try_from(number).ok()?.checked_sub(1));
            if let Some(file) = number.and_then(|number| offered.get(number)).filter(|file| !chosen.contains(file)) {
                shows.insert(file.id.clone(), cut(said["shows"].as_str().unwrap_or_default(), 160));
                chosen.push(file.clone());
            }
        }
        if chosen.is_empty() && !said.contains_key("files") {
            chosen = spread(offered, most);
        }
        chosen.truncate(most);
        by_time(&mut chosen);
        let seen = chosen.iter().map(|file| SeenFile {
            id: file.id.clone(),
            name: file.name.clone(),
            folder: file.folder.clone(),
            taken: file.taken.clone().unwrap_or_default(),
            shows: shows.remove(&file.id).filter(|text| !text.is_empty()).unwrap_or_else(|| "not looked at".into()),
            ..SeenFile::default()
        });
        let seen: Vec<SeenFile> = seen.collect();
        self.production.change(|video| {
            video.seen_footage.retain(|old| seen.iter().all(|new| new.id != old.id));
            video.seen_footage.extend(seen);
            video.seen_footage.sort_by_key(|file| when(&file.taken));
        });
        Ok(chosen)
    }

    /// Writes down which of the user's files are in the video. A video does not fail over it.
    pub(super) async fn report_footage(&self) {
        let (desk, video, folder) = (self.desk.clone(), self.video(), self.production.folder());
        let found = busy(move |_| {
            let page = fs::read_to_string(folder.join("web/index.html"))?;
            let sounds = PageSounds::read(&page, video.duration, &folder.join("build"), &desk.places.sound_effects()?);
            report(&video, &page, &sounds.sounds, &desk.library)
        })
        .await;
        match found {
            Ok(report) => self.production.change(|video| video.footage_report = report),
            Err(e) => {
                takeworks_video::diagnostic!("{}: could not tell which files are used: {e}", self.production.id())
            }
        }
    }
}

fn report(video: &Video, page: &str, sounds: &[Effect], library: &Library) -> Result<Option<FootageReport>> {
    let named = library.mentioned(place(video), &written(video))?;
    if video.footage.is_empty() && named == Default::default() {
        return Ok(None);
    }
    let views = library.folder_views()?;
    let name_of = |id: &str| views.iter().find(|view| view.folder.id == id).map(|view| view.folder.name.clone());
    let page = parse_page(page);
    let mut report = FootageReport::default();
    let mut in_it = BTreeSet::new();
    for clip in &video.footage {
        let heard = sounds.iter().filter_map(|sound| match sound {
            Effect::Clip { t, clip: name, .. } if *name == clip.clip => Some(*t),
            _ => None,
        });
        let mut moments: Vec<f64> = heard.collect();
        let shown = moments_of_clip(&page, &clip.clip);
        if shown.is_none() && moments.is_empty() {
            continue;
        }
        moments.extend(shown.unwrap_or_default());
        moments.sort_by(f64::total_cmp);
        moments.dedup();
        in_it.insert(clip.id.clone());
        report.used.push(UsedFile {
            name: clip.name.clone(),
            folder: name_of(&clip.folder).unwrap_or_default(),
            at: moments,
            ..UsedFile::default()
        });
    }
    let reason = |name: &str| video.left_out.get(&simple(name)).cloned().unwrap_or_default();
    for file in named.files.iter().filter(|file| !in_it.contains(&file.id)) {
        let reason = if video.is_cut {
            "This video is cut from its source, so your own files are not added yet".to_owned()
        } else {
            reason(&file.name)
        };
        report.unused.push(UnusedFile { name: file.name.clone(), reason, ..UnusedFile::default() });
    }
    for name in named.missing {
        let reason = "This folder was not found on this computer".to_owned();
        report.unused.push(UnusedFile { name, reason, ..UnusedFile::default() });
    }
    for view in views {
        let used = report.used.iter().filter(|file| file.folder == view.folder.name).count();
        if used > 0 || named.folders.iter().any(|folder| folder.id == view.folder.id) {
            report.folders.push(UsedFolder {
                name: view.folder.name,
                used: used as i64,
                files: view.files as i64,
                ..UsedFolder::default()
            });
        }
    }
    Ok(Some(report))
}

#[cfg(test)]
mod tests {
    use takeworks_video::Clip;

    use super::*;

    #[test]
    fn left_out_lines_leave_the_answer() {
        let (answer, reasons) = take_left_out(
            "Done, the hill opens at 2 s.\n- LEFT OUT \"Beach.MOV\": too dark to see.\n**LEFT OUT** “My dog”: not about dogs",
        );
        assert_eq!(answer, "Done, the hill opens at 2 s.");
        assert_eq!(reasons["beach"], "too dark to see.");
        assert_eq!(reasons["my dog"], "not about dogs");
    }

    #[test]
    fn the_report_names_what_is_in_and_what_is_not() {
        let home = tempfile::tempdir().unwrap();
        let library = Library::new(home.path().join("built-in"), home.path().join("user"));
        let files = ["hill.png", "beach.png"].map(|name| {
            let file = home.path().join(name);
            let color = image::Rgb([u8::try_from(name.len()).unwrap(); 3]);
            image::RgbImage::from_pixel(32, 32, color).save(&file).unwrap();
            library.add_footage(&file, name, "all", "").unwrap()
        });
        let clip = |file: &Footage, name: &str| Clip {
            clip: name.into(),
            id: file.id.clone(),
            name: file.name.clone(),
            kind: file.kind,
            ..Clip::default()
        };
        let mut video = Video { id: "v-1".into(), idea: "@hill and @beach".into(), ..Video::default() };
        video.footage = vec![clip(&files[0], "hill"), clip(&files[1], "beach")];
        video.left_out.insert("beach".into(), "too dark".into());
        let page = r#"<div class="clip" data-start="3"><img src="clips/hill.jpg"></div>"#;

        let told = report(&video, page, &[], &library).unwrap().unwrap();
        assert_eq!((told.used.len(), told.used[0].name.as_str(), told.used[0].at.clone()), (1, "hill.png", vec![3.0]));
        assert_eq!((told.unused.len(), told.unused[0].reason.as_str()), (1, "too dark"));

        let quiet = Video { id: "v-2".into(), idea: "a cat".into(), ..Video::default() };
        assert!(report(&quiet, page, &[], &library).unwrap().is_none());
    }
}
