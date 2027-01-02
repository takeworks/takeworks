//! New videos: from an idea, from a recording, and in another frame.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::{Map, Value};
use takeworks_library::ChosenTemplate;
use takeworks_prompts::{Kit, Mentionable, add_documents, find_mentions, wants_3d};
use takeworks_sources::links;
use takeworks_video::{Frame, Language, Mention, Mode, MusicChoice, StepName, Steps, Video, first_title, new_id};

use super::{Maker, message::new_score, plan::SHORTEST_SCRIPT, voice::copy_folder, write_json};
use crate::{
    Desk, Error, Result, answer,
    production::now,
    text::{bare, cut},
    work::busy,
};

/// How many older videos a video can refer to.
const MOST_MENTIONS: usize = 5;
/// Recordings the app can read.
pub const RECORDINGS: [&str; 7] = ["aac", "m4a", "m4v", "mov", "mp3", "mp4", "wav"];

/// What a new video starts from.
#[derive(Debug, Default)]
pub struct NewVideo {
    /// The request as typed, with the names of templates.
    pub idea: String,
    /// Whether it goes on by itself up to the file.
    pub is_automatic: bool,
    /// The project it belongs to.
    pub project: Option<String>,
    /// Whether it leaves the user's style out.
    pub skip_style: bool,
    /// The frame, when it was chosen.
    pub aspect: Option<String>,
    /// The frame when neither a choice nor the request says one.
    pub usual_aspect: Option<String>,
    /// Documents that came with it, as the interface sends them.
    pub documents: Value,
    /// Another program that asks for the video.
    pub outside: Option<String>,
    /// What that program decided already.
    pub choices: Option<Map<String, Value>>,
    /// Whether it waits for somebody to start it.
    pub is_paused: bool,
    /// The user's recording. It is moved into the video.
    pub recording: Option<PathBuf>,
    /// Code of a song the user attached as the music of this video.
    pub music: Option<String>,
    /// Lines the person wrote that are used exactly as the narration or the words on screen, in order.
    pub script: Option<Vec<String>>,
    /// Length the person asked for, in seconds.
    pub seconds: Option<f64>,
}

/// The program's file name for a recording.
fn recording_name(file: &Path) -> String {
    format!("recording.{}", file.extension().unwrap_or_default().to_string_lossy().to_lowercase())
}

/// Moves a file, also from another disk.
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if fs::rename(from, to).is_err() {
        fs::copy(from, to)?;
        fs::remove_file(from)?;
    }
    Ok(())
}

impl Desk {
    /// Makes a new video and starts to work on it.
    pub async fn create(self: &Arc<Self>, new: NewVideo) -> Result<Maker> {
        let desk = self.clone();
        let (video, start) = busy(move |_| desk.prepare(new)).await?;
        let maker = self.maker(self.productions.add(video));
        maker.keep_frame_of_template().await?;
        maker.production.change(|_| ());
        if start {
            maker.start();
        }
        Ok(maker)
    }

    fn prepare(&self, new: NewVideo) -> Result<(Video, bool)> {
        let app = self.crew.language();
        let (idea, tagged) = self.library.tagged_templates(&new.idea)?;
        if idea.is_empty() {
            return Err(Error::Refused("Type an idea first"));
        }
        let (choices, templates) = self.library.project_choices(new.project.as_deref(), &tagged, new.skip_style)?;
        let id = new_id();
        let folder = self.videos.folder(&id);
        fs::create_dir_all(folder.join("logs"))?;
        let is_recorded = new.recording.is_some();
        if let Some(recording) = &new.recording {
            move_file(recording, &folder.join(recording_name(recording)))?;
        }
        let known = |code: &Option<String>| code.as_deref().and_then(Frame::from_code);
        let frame = known(&new.aspect).or_else(|| Frame::requested(&idea)).or_else(|| known(&new.usual_aspect));
        let start = Video {
            id,
            score: Some(new_score(None)),
            // a recording says it itself, once it is heard
            language: Some(if Language::for_video(&idea, app).is_english() { "en" } else { "vi" }.to_owned()),
            use_3d: wants_3d(&idea, &templates, app),
            name: self.productions.unique_title(&first_title(&idea), ""),
            mode: if new.is_automatic { Mode::Auto } else { Mode::Together },
            created: now(),
            idea_shown: new.idea,
            first_templates: self.template_names(&templates)?,
            aspect: Some(frame.map_or("9x16", |frame| frame.code).to_owned()),
            recorded: is_recorded,
            seconds: new.seconds,
            steps: Steps::new(if is_recorded { StepName::RECORDED } else { StepName::USUAL }),
            outside: new.outside,
            templates,
            idea,
            ..Video::default()
        };
        let mut video = with_fields(start, &choices)?;
        if let Some(code) = new.music.as_deref().filter(|code| !code.is_empty())
            && let Some(track) = self.library.track(code)?
        {
            video.music = Some(MusicChoice { code: Some(track.code), ..MusicChoice::default() });
        }
        (video.documents, _) = add_documents(Vec::new(), &new.documents);
        let text = video.idea_shown.clone();
        self.mention(&mut video, &text)?;
        if let Some(choices) = &new.choices {
            follow(&mut video, choices);
        }
        if let Some(lines) = &new.script {
            let script: Vec<&str> =
                lines.iter().map(String::as_str).map(str::trim).filter(|line| !line.is_empty()).collect();
            if !script.is_empty() {
                video.given_script = Some(script.join("\n"));
                video.skip_sources = true;
                video.tools_chosen = true;
            }
        }
        Ok((video, !new.is_paused))
    }

    /// Every name a template goes by, in both languages.
    fn template_names(&self, templates: &[ChosenTemplate]) -> Result<Vec<String>> {
        let all = self.library.templates()?;
        let names = templates.iter().flat_map(|used| {
            let known = all.iter().find(|template| template.slug == used.slug);
            let english = known.and_then(|template| template.english.as_ref()?["name"].as_str().map(str::to_owned));
            [Some(used.name.clone()), Some(used.slug.clone()), english]
        });
        Ok(names.flatten().filter(|name| !name.is_empty()).collect())
    }

    /// Finds the videos a text names with `@` and keeps them with the video. The answer is what is new.
    pub(super) fn mention(&self, video: &mut Video, text: &str) -> Result<Vec<Mention>> {
        if !text.contains('@') {
            return Ok(Vec::new());
        }
        let others = self.productions.list().into_iter().filter(|other| other.id() != video.id);
        let others: Vec<Mentionable> = others
            .map(|other| {
                other.read(|video| Mentionable {
                    id: video.id.clone(),
                    name: video.name.clone(),
                    created: video.created,
                    project: video.project.clone(),
                    has_script: !video.script.is_empty(),
                })
            })
            .collect();
        let projects = self.library.projects()?;
        let projects: Vec<_> = projects.into_iter().map(|project| (project.id, project.name)).collect();
        let found = find_mentions(text, &others, &projects).into_iter().filter_map(|id| {
            let name = others.iter().find(|other| other.id == id)?.name.clone();
            Some(Mention { id, name })
        });
        let found: Vec<Mention> = found.collect();
        video.mentions.retain(|old| found.iter().all(|new| new.id != old.id));
        video.mentions.extend(found.clone());
        let extra = video.mentions.len().saturating_sub(MOST_MENTIONS);
        video.mentions.drain(..extra);
        Ok(found)
    }
}

/// The video with what its project says.
fn with_fields(video: Video, more: &impl serde::Serialize) -> Result<Video> {
    let mut fields = crate::production::json_of(video);
    if let (Value::Object(fields), Value::Object(more)) = (&mut fields, crate::production::json_of(more)) {
        fields.extend(more);
    }
    Ok(serde_json::from_value(fields).map_err(std::io::Error::other)?)
}

/// Does what another program decided already.
fn follow(video: &mut Video, choices: &Map<String, Value>) {
    let is = |name: &str, value: bool| choices.get(name).is_some_and(|choice| *choice == value);
    let script = answer::text(choices, "script", usize::MAX);
    // it has to be in the request, what a program adds does not count
    let is_given = is("given_script", true)
        && script.chars().count() >= SHORTEST_SCRIPT
        && bare(&video.idea).contains(&bare(&script));
    video.given_script = is_given.then_some(script);
    video.skip_sources = if links(&video.idea).is_empty() {
        is("find_sources_tool", false) || is_given && !is("find_sources_tool", true)
    } else {
        // who gives a link wants what is behind it
        is_given
    };
    (video.silent, video.about_place) = (is("voice", false), is("about_place", true));
    video.tools_chosen = true;
}

/// The same video for another frame: its words, its voice and its sources, without the pictures.
fn in_frame(video: &Video, frame: Frame) -> Video {
    let video = video.clone();
    let mut steps = video.steps;
    steps.reset([StepName::Visuals, StepName::Check, StepName::Export]);
    let mut other = video.other;
    other.retain(|name, _| name == "end_mark");
    Video {
        id: new_id(),
        name: format!("{} ({})", video.name, frame.ratio()),
        aspect: Some(frame.code.to_owned()),
        copied_from: Some(video.id),
        created: now(),
        steps,
        idea: video.idea,
        idea_shown: video.idea_shown,
        language: video.language,
        use_3d: video.use_3d,
        globe: video.globe,
        about_place: video.about_place,
        places: video.places,
        mode: video.mode,
        templates: video.templates,
        first_templates: video.first_templates,
        recorded: video.recorded,
        voice_swapped: video.voice_swapped,
        duration: video.duration,
        sentences: video.sentences,
        script: video.script,
        sources: video.sources,
        doubts: video.doubts,
        citations: video.citations,
        link: video.link,
        skip_sources: video.skip_sources,
        silent: video.silent,
        tools_chosen: video.tools_chosen,
        recheck: video.recheck,
        english_voice: video.english_voice,
        eleven_voice: video.eleven_voice,
        reverb: video.reverb,
        music: video.music,
        score: video.score,
        pictures: video.pictures,
        project: video.project,
        given_script: video.given_script,
        mentions: video.mentions,
        documents: video.documents,
        is_cut: video.is_cut,
        is_beat: video.is_beat,
        cut_music: video.cut_music,
        narration: video.narration,
        parts: video.parts,
        origin: video.origin,
        chosen_tools: video.chosen_tools,
        visual_instructions: video.visual_instructions,
        other,
        ..Video::default()
    }
}

/// Copies what [`in_frame`] still needs from the folder of the first video.
fn copy_material(from: &Path, to: &Path, id: &str) -> Result<()> {
    fs::create_dir_all(to.join("logs"))?;
    fs::create_dir_all(to.join("web"))?;
    for part in ["build", "voice", "web/pictures"] {
        if from.join(part).is_dir() {
            copy_folder(&from.join(part), &to.join(part), &|_| true)?;
        }
    }
    for file in fs::read_dir(from)?.flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let is_own = matches!(name.as_str(), "app.json" | "app.tmp" | super::timeline::HISTORY)
            || name.ends_with(".mp4")
            || name.starts_with(id);
        if file.path().is_file() && !is_own {
            fs::copy(file.path(), to.join(name))?;
        }
    }
    fs::copy(from.join("web/index.html"), to.join("web/original.html"))?;
    Ok(())
}

impl Maker {
    /// Some templates only come in one frame.
    pub(super) async fn keep_frame_of_template(&self) -> Result<()> {
        if self.look_kit().await? == Some(Kit::Paintings) && self.production.read(|video| video.frame().code != "9x16")
        {
            self.production.change(|video| video.aspect = Some("9x16".into()));
            self.say("This skill only comes in 9:16, so I'm using that.");
        }
        Ok(())
    }

    /// Changes the frame. Before anything is drawn that is done in place. Later it makes another video with the
    /// same words and voice, and this one stays as it is.
    pub async fn change_frame(&self, code: &str) -> Result<Self> {
        let _turn = self.production.command.lock().await;
        self.use_frame(code).await
    }

    pub(super) async fn use_frame(&self, code: &str) -> Result<Self> {
        let frame = Frame::from_code(code).ok_or(Error::Refused("That frame isn't available"))?;
        let video = self.video();
        if video.frame() == frame {
            return Err(Error::Refused("The video already uses this frame"));
        }
        if self.has_timeline() && self.is_from_timeline() {
            self.production.change(|video| {
                video.aspect = Some(frame.code.to_owned());
                if let Some(timeline) = video.timeline.known_mut() {
                    timeline.use_frame((frame.width, frame.height));
                }
                super::timeline::has_changed(video);
            });
            self.move_captions(video.frame());
            self.draw_cover();
            return Ok(self.clone());
        }
        if self.look_kit().await? == Some(Kit::Paintings) {
            return Err(Error::Refused("This skill only comes in 9:16"));
        }
        if !video.steps.has_begun(StepName::Visuals) {
            let times = self.production.web().join("narration.json");
            if times.is_file() {
                let mut old: Value = super::voice::read_json(&times)?;
                old["aspect"] = frame.code.into();
                write_json(&times, &old)?;
            }
            self.production.change(|video| video.aspect = Some(frame.code.to_owned()));
            return Ok(self.clone());
        }
        if self.production.is_running() {
            return Err(Error::Refused("The agent is working. Change the frame when it's done"));
        }
        if video.review.is_some() {
            return Err(Error::Refused("Keep or discard the edit first"));
        }
        if !video.steps.is_done(StepName::Visuals) {
            return Err(Error::Refused("The video isn't built yet"));
        }
        let is_there = |other: &Video| other.copied_from.as_ref() == Some(&video.id) && other.frame() == frame;
        if let Some(known) = self.desk.productions.list().into_iter().find(|other| other.read(is_there)) {
            return Ok(self.desk.maker(known));
        }
        let copy = in_frame(&video, frame);
        let (from, to, id) = (self.production.folder(), self.desk.videos.folder(&copy.id), video.id);
        busy(move |_| copy_material(&from, &to, &id)).await?;
        let maker = self.desk.maker(self.desk.productions.add(copy));
        maker.prepare_page().await?;
        maker.say(format!(
            "I'm rebuilding the visuals for {}. Script and voice stay the same, and the original video is still there.",
            frame.ratio()
        ));
        maker.start();
        Ok(maker)
    }
}

/// The name of a recording as an idea.
pub fn idea_of_recording(name: &str, app: Language) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy();
    let kind = if app == Language::English { "Recording" } else { "Bản thu" };
    format!("{kind} {}", cut(&stem, 60))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn another_program_cannot_invent_a_script() {
        let script = "A sentence that is long enough to count. ".repeat(4);
        let choices =
            |script: &str| json!({"given_script": true, "script": script, "voice": false}).as_object().unwrap().clone();
        let mut video = Video { idea: format!("Read this: {script}"), ..Video::default() };
        follow(&mut video, &choices(&script));
        assert!(video.given_script.is_some() && video.skip_sources && video.silent && video.tools_chosen);
        follow(&mut video, &choices(&"Something else entirely, and long. ".repeat(5)));
        assert!(video.given_script.is_none() && !video.skip_sources);
        video.idea += " https://example.com/a";
        follow(&mut video, json!({"find_sources_tool": false}).as_object().unwrap());
        assert!(!video.skip_sources, "a link is always read");
    }

    #[test]
    fn another_frame_keeps_the_words_and_not_the_pictures() {
        let mut video =
            Video { id: "a".into(), name: "Cats".into(), script: vec!["x".into()], version: 4, ..Video::default() };
        video.other.insert("end_mark".into(), json!(1));
        video.other.insert("something".into(), json!(1));
        video.session = Some("s".into());
        video.steps.get(StepName::Script).state = takeworks_video::StepState::Done;
        video.steps.get(StepName::Visuals).state = takeworks_video::StepState::Done;
        let copy = in_frame(&video, Frame::from_code("16x9").unwrap());
        assert_eq!((copy.name.as_str(), copy.copied_from.as_deref()), ("Cats (16:9)", Some("a")));
        assert_eq!((copy.script.len(), copy.version, copy.session, copy.other.len()), (1, 0, None, 1));
        assert!(copy.steps.is_done(StepName::Script) && !copy.steps.has_begun(StepName::Visuals));
    }

    #[test]
    fn a_project_fills_in_what_it_knows() {
        let video =
            with_fields(Video { idea: "x".into(), ..Video::default() }, &json!({"eleven_voice": "v", "reverb": -18}));
        let video = video.unwrap();
        assert_eq!((video.idea.as_str(), video.eleven_voice.as_deref(), video.reverb), ("x", Some("v"), Some(-18.0)));
    }
}
