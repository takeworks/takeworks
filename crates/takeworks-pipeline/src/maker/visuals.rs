//! Lets the agent draw and change the page.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use serde_json::Value;
use takeworks_agent::{
    Shell, place_helper,
    turn::{Activity, Event, Inbox},
};
use takeworks_page::edits;
use takeworks_prompts::{self as prompts, Kit, PHOTO_COMMAND, SILENT_NOTE};
use takeworks_settings::AgentId;
use takeworks_sources::{is_youtube, links, photograph_site};

use super::{Maker, footage::take_left_out, lines, scenes::has_scenes};
use crate::{Error, Result, crew::Turn, work::busy};

/// The longest an agent may work on the page at once.
const PATIENCE: Duration = Duration::from_secs(2400);
/// Above this an agent loses track of the whole, and every turn costs more.
const FULL_MEMORY: f64 = 0.8;
const DRAWN_BEFORE: &str =
    "\n\nindex.html already exists: read it first, do only the task below, do not rewrite it from scratch.\n\n";

/// The version being drawn.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawing {
    /// The page.
    pub page: String,
    /// Whether the agent is still writing it.
    pub is_unfinished: bool,
    /// Another one means another page.
    pub version: String,
}

fn says(activity: Activity) -> &'static str {
    match activity {
        Activity::Draws => "Drawing and animating",
        Activity::Edits => "Editing scenes",
        Activity::TakesPhotos => "Taking test shots to self-check",
        Activity::LooksAtPhotos => "Reviewing frames",
        Activity::ReadsStyle => "Reviewing the skill style",
        Activity::ReadsTiming => "Reading the script and word timings",
        Activity::ReadsPage => "Reading the build again",
        Activity::Waits => "The model is busy, retrying",
    }
}

/// What agents other than Claude have to know about their tools.
pub(super) fn tool_rules(agent: AgentId, program: &str) -> String {
    let files = match agent {
        AgentId::Api | AgentId::Byok => format!(
            "Use list_files, read_file, search, write_file and edit_file for files; open see-1.jpg and see-2.jpg with read_file; run commands with run: only {program} works."
        ),
        AgentId::Agy => format!(
            "Besides {program} you may only run ls, cat, head, tail, wc, grep and rg, one command at a time, no chaining and no redirecting to files. Edit files with the file tool and open see-1.jpg and see-2.jpg with the read tool. Other commands are blocked."
        ),
        _ => "Inside this folder you may freely run commands to read and edit files (cat, sed, rg). Open see-1.jpg and see-2.jpg with the image viewer.".to_owned(),
    };
    format!(
        "\n\n{files} The photo command can take up to a minute: wait for its output. Nobody answers questions midway: decide yourself and finish. Take photos only with the photo command: open no browser or other tool, create no files outside this folder. If the photo command fails twice, stop trying and say you could not check the picture."
    )
}

/// In a Windows shell, JSON inside a command could carry a second command along, so its rules only let a file
/// through.
pub(super) fn windows_note(shell: Shell, program: &str) -> String {
    if shell != Shell::Windows {
        return String::new();
    }
    format!(
        "\n\nOn this computer the input of a tool never goes into the command: write the JSON to args.json first, then run {program} run <tool> args.json or {program} call <server> <tool> args.json."
    )
}

impl Maker {
    /// Draws the whole page for the first time, or anew.
    pub(super) async fn draw(&self) -> Result<()> {
        self.keep_version()?;
        self.production.change(|video| video.session = None);
        let prompt = self.drawing_rules().await?;
        let words = self.work_on_page(prompt, true).await?;
        self.say(words);
        let has_captions = self
            .with_studio(|_, _| Ok(()))
            .await
            .map(|()| self.production.read(|video| video.templates.iter().any(|t| !t.captions.is_empty())))?;
        if has_captions && !self.production.read(|video| video.must_record_again) {
            // a caption style that ships with the app looks exactly like in its demo
            self.swap_drawn_captions().await?;
        }
        self.note_scenes();
        Ok(())
    }

    /// Everything the agent has to know to draw this video.
    async fn drawing_rules(&self) -> Result<String> {
        if self.production.read(|video| video.is_cut) {
            return self.rules_for_a_cut();
        }
        self.ask_about_missing_brand().await?;
        if self.look_kit().await? != Some(Kit::Paintings) {
            self.prepare_launch_kit().await?;
        }
        let idea = self.production.read(|video| video.shown_idea().to_owned());
        let footage = self.prepare_footage(&idea, false).await?;
        self.with_studio(move |studio, video| Ok(prompts::draw(studio, video, &footage))).await
    }

    /// Before drawing, says once what the request names that the project's brand does not have. The drawing goes on
    /// with a substitute, and the person can add the real font or artwork and draw again.
    async fn ask_about_missing_brand(&self) -> Result<()> {
        if self.production.read(|video| video.brand_asked) {
            return Ok(());
        }
        let missing = self.with_studio(|studio, video| Ok(prompts::missing_brand_assets(studio, video))).await?;
        if missing.is_empty() {
            return Ok(());
        }
        self.production.change(|video| video.brand_asked = true);
        let list = missing.join(", ");
        let is_english = self.production.read(|video| video.talk_language(self.app_language()).is_english());
        self.say(if is_english {
            format!(
                "Your request mentions {list}, but this project's brand does not have it yet. Add it to the project's brand in TakeWorks and draw again; for now I'll go on with the closest substitute."
            )
        } else {
            format!(
                "Yêu cầu của bạn nhắc đến {list}, nhưng brand của dự án chưa có. Hãy thêm vào brand của dự án trong TakeWorks rồi vẽ lại; còn bây giờ mình sẽ dùng thứ gần giống nhất."
            )
        });
        Ok(())
    }

    /// Copies the project's brand files next to the page, under the names the drawing prompt speaks of.
    fn copy_brand(&self, web: &std::path::Path) -> Result<()> {
        let Some(project) = self.production.read(|video| video.project.clone()).filter(|project| !project.is_empty())
        else {
            return Ok(());
        };
        let brand = self.desk.library.brand(&project)?;
        if brand.is_empty() {
            return Ok(());
        }
        let folder = web.join("brand");
        fs::create_dir_all(&folder)?;
        for file in brand.files() {
            let source = self.desk.library.brand_file(&project, &file.file);
            let target = folder.join(&file.name);
            if source.is_file() && fs::read(&source).ok() != fs::read(&target).ok() {
                fs::copy(&source, &target)?;
            }
        }
        Ok(())
    }

    /// Photographs the page of a product once, and adds the launch scenes when there are enough pictures.
    async fn prepare_launch_kit(&self) -> Result<()> {
        let folder = self.production.web().join("site");
        let is_promo = self.with_studio(|studio, video| Ok(prompts::is_promo(studio, video))).await?;
        let idea = self.production.read(|video| video.idea.clone());
        let page = links(&idea).into_iter().find(|link| !is_youtube(link));
        if let (Some(page), true, false) = (page, is_promo, folder.join("site.json").exists()) {
            self.production.step("Taking pictures of the product page");
            // the video can be made without them
            if let Err(e) = self.photograph_website(&page, &folder).await {
                takeworks_video::diagnostic!("{}: no pictures of the website: {e}", self.production.id());
            }
        }
        let has_pictures =
            self.with_studio(|studio, video| Ok(!prompts::launch_pictures(studio, video).is_empty())).await?;
        if has_pictures {
            let (places, video, web) = (self.desk.places.clone(), self.video(), self.production.web());
            busy(move |_| places.copy_launch_kit(&video, &web)).await?;
        }
        Ok(())
    }

    async fn photograph_website(&self, page: &str, folder: &Path) -> Result<()> {
        let camera = self.desk.camera.clone();
        let program = busy(move |stop| camera.website_program(stop)).await?.ok_or(Error::NoCamera)?;
        photograph_site(&self.desk.web, &program, page, folder).await?;
        Ok(())
    }

    /// One turn of the agent in the folder of the page. It may only change files there and start the app's
    /// program. The answer is what it says about its work.
    pub(super) async fn work_on_page(&self, task: String, is_first: bool) -> Result<String> {
        let agent = self.agent()?;
        let web = self.production.web();
        fs::create_dir_all(&web)?;
        self.copy_brand(&web)?;
        self.choose_session(agent, &web).await?;
        fs::write(web.join("effects.md"), self.desk.places.sound_effects()?.guide())?;
        let has_times = self.production.read(|video| video.duration > 0.0 && !video.sentences.is_empty());
        if has_times && !web.join("paintings.md").exists() {
            self.copy_paintings(&web).await?;
        }
        let mut prompt = task;
        prompt += &self.globe_on_request(&web).await?;
        prompt += &self.with_studio(|studio, video| Ok(prompts::talk(studio, video))).await?;
        if self.production.read(|video| video.silent) {
            prompt += SILENT_NOTE;
        }
        prompt += &self.describe_tools(&web, Shell::of(agent.id())).await?;
        self.attach_edits()?;
        let folder = web.clone();
        prompt +=
            &self.with_studio(move |studio, video| Ok(prompts::place_references(studio, video, &folder)?)).await?;
        prompt += &self.production.read(|video| edits::describe(&video.manual_edits));
        if !is_first && self.production.read(has_scenes) {
            self.tell_timeline().await?;
            prompt += &prompts::cut_scenes(&self.helper(agent));
        }
        if self.production.read(|video| !video.locked.is_empty()) {
            prompt += &self.production.read(prompts::keep_locked);
        }
        let session = self.production.read(|video| video.session.clone());
        if session.is_none() && !is_first {
            prompt = format!("{}{DRAWN_BEFORE}{prompt}", self.drawing_rules().await?);
        }
        let program = self.helper(agent);
        if agent != AgentId::Claude {
            if session.is_none() {
                prompt += &tool_rules(agent, &program);
            }
            prompt = prompt.replace(PHOTO_COMMAND, "- The photo command:");
            if session.is_none() {
                prompt += &windows_note(Shell::of(agent.id()), &program);
            }
        }
        self.copy_template_pages(&web).await?;
        prompt = self.with_new_names(prompt);

        let inbox = Arc::new(Inbox::default());
        // however this ends, nobody talks to an agent that is gone
        let _open = Open(self);
        self.production.set_inbox(Some(inbox.clone()));
        let turn = Turn {
            effort: self.desk.crew.chosen_effort(agent)?.unwrap_or_else(|| usual_effort(agent).to_owned()),
            folder: Some(web.clone()),
            may_edit: true,
            program,
            patience: PATIENCE,
            is_large: true,
            spent: self.production.read(|video| video.session_price),
            ..Turn::new(agent)
        };
        let mut show = |event: Event| self.show_work(event);
        let answer = tokio::select! {
            answer = self.turn(turn, &prompt, session, &inbox, &mut show) => answer?,
            never = self.run_errands(&web) => match never {},
        };
        self.attach_edits()?;
        if !self.has_page() {
            return Err(Error::NothingDrawn(agent.name()));
        }
        let (words, left_out) = take_left_out(&answer.text);
        self.production.change(|video| {
            (video.session, video.renamed) = (answer.session, false);
            video.version += 1;
            video.left_out.extend(left_out);
        });
        Ok(words)
    }

    /// An agent that goes on with a conversation from before files were renamed is told so once.
    pub(super) fn with_new_names(&self, prompt: String) -> String {
        let is_untold = self.production.read(|video| video.renamed && video.session.is_some());
        if is_untold { format!("{}{prompt}", crate::new_names::TELL_AGENT) } else { prompt }
    }

    /// Forgets the conversation when it cannot go on: another agent had it, its program changed, or its memory
    /// is nearly full. A new one gets the rules again and reads the page.
    pub(super) async fn choose_session(&self, agent: AgentId, web: &Path) -> Result<()> {
        let has_other = self.production.read(|video| video.session_agent.as_deref().unwrap_or("claude") != agent.id());
        let is_program_new = place_helper(web, &self.desk.crew.helper)?;
        let (host, folder) = (self.desk.host.clone(), self.production.folder());
        let is_full = self.production.read(|video| video.session.is_some())
            && busy(move |_| Ok(host.memory_fill(&folder)))
                .await?
                .is_some_and(|(owner, fill)| owner == agent.id() && fill > FULL_MEMORY);
        self.production.change(|video| {
            if has_other || is_program_new || is_full {
                video.session = None;
            }
            if video.session.is_none() {
                video.session_price = 0.0;
            }
            video.session_agent = Some(agent.id().to_owned());
        });
        Ok(())
    }

    /// Shows what the agent does while it works.
    pub(super) fn show_work(&self, event: Event) {
        let production = &self.production;
        match event {
            Event::Speaks => production.start_text("story"),
            Event::Words(words) => production.write(|text| *text += &words),
            Event::Spoke => production.end_text(),
            Event::Writes => production.writes_file(true),
            Event::Piece(piece) => production.add_to_file(&piece),
            // from here the page on disk is newer
            Event::Wrote => production.writes_file(false),
            Event::Does(activity) => production.step(says(activity)),
            Event::Answered(text) if !text.is_empty() => self.say(text),
            Event::Answered(_) | Event::Used(_) => {}
        }
    }

    /// The finished pages of the user's own templates, to read how they were drawn.
    async fn copy_template_pages(&self, web: &Path) -> Result<()> {
        let (templates, web) = (self.production.read(|video| video.templates.clone()), web.to_owned());
        self.with_library(move |library| {
            for template in &templates {
                if let Some(page) = library.template_page(template) {
                    fs::copy(page, web.join(format!("style-{}.html", template.slug)))?;
                }
            }
            Ok(())
        })
        .await
    }

    /// Puts the user's edits by hand into the page. A page that has them already is not written, so that it can
    /// be seen whether an agent changed it.
    pub(super) fn attach_edits(&self) -> Result<()> {
        let web = self.production.web();
        let edits = self.production.read(|video| video.manual_edits.clone());
        edits::add_fonts(&edits, &self.desk.places.assets, &web.join("kit"))?;
        for name in ["index.html", "before.html"] {
            let file = web.join(name);
            if !file.is_file() {
                continue;
            }
            let page = fs::read_to_string(&file)?;
            let attached = edits::attach(&page, &edits, false);
            if attached != page {
                fs::write(file, attached)?;
            }
        }
        Ok(())
    }

    /// Pages from before each change, oldest first.
    pub(super) fn versions(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.production.folder().join("versions")).into_iter().flatten().flatten();
        let mut pages: Vec<_> =
            files.map(|file| file.path()).filter(|path| path.extension().is_some_and(|e| e == "html")).collect();
        pages.sort();
        pages
    }

    /// Keeps the page as it is now, to go back to.
    pub(super) fn keep_version(&self) -> Result<()> {
        if self.has_page() {
            let folder = self.production.folder().join("versions");
            fs::create_dir_all(&folder)?;
            // after some were taken away the count could name one that is still there
            let last = self.versions().last().and_then(|page| page.file_stem()?.to_str()?.parse::<usize>().ok());
            let next = last.map_or(0, |last| last + 1);
            fs::copy(self.production.web().join("index.html"), folder.join(format!("{next:03}.html")))?;
        }
        Ok(())
    }

    /// The page as far as it is drawn: what the agent is writing, or the file on disk.
    pub fn drawing(&self) -> Drawing {
        if let Some(input) = self.production.unfinished_file()
            && let Some(page) = page_in(&input)
        {
            return Drawing { page, is_unfinished: true, version: format!("d{}", input.chars().count()) };
        }
        let file = self.production.web().join("index.html");
        let changed = fs::metadata(&file).and_then(|about| about.modified()).ok();
        let changed = changed.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
        match (fs::read_to_string(&file), changed) {
            (Ok(page), Some(time)) => Drawing { page, is_unfinished: false, version: format!("f{}", time.as_nanos()) },
            _ => Drawing::default(),
        }
    }
}

/// How long an agent thinks about a page when the user did not say.
pub(super) fn usual_effort(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Agy => "high",
        AgentId::Codex => "medium",
        AgentId::Claude | AgentId::Grok | AgentId::Cursor | AgentId::Api | AgentId::Byok => "",
    }
}

/// While it lives, messages reach the agent.
pub(super) struct Open<'a>(pub(super) &'a Maker);

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0.production.set_inbox(None);
        self.0.production.writes_file(false);
    }
}

/// The page in the input of a tool that writes a file. The input is JSON, and may stop anywhere.
fn page_in(input: &str) -> Option<String> {
    const FIELD: &str = "\"content\"";
    let start = input.find(FIELD)?;
    let (before, after) = (&input[..start], &input[start + FIELD.len()..]);
    let end = after.char_indices().rev().nth(299).map_or(0, |(at, _)| at);
    if !before.contains("index.html") && !after[end..].contains("index.html") {
        return None;
    }
    let text = after.trim_start_matches([' ', ':', '\n']);
    if let Some(Ok(Value::String(page))) = serde_json::Deserializer::from_str(text).into_iter().next() {
        return Some(page);
    }
    // it stops in the middle, maybe inside an escape such as \u00e1
    let ends = text.char_indices().rev().map(|(at, c)| at + c.len_utf8()).take(8);
    ends.into_iter().find_map(|end| serde_json::from_str(&format!("{}\"", &text[..end])).ok())
}

/// The list of changes the user wants in the pictures, for the end of a prompt.
pub(super) fn wishes(title: &str, list: &[String]) -> String {
    if list.is_empty() { String::new() } else { format!("\n{title}{}", lines(list)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_shows_up_while_it_is_written() {
        let input = r#"{"file_path": "/web/index.html", "content": "<p class=\"a\">é\n</p>"}"#;
        assert_eq!(page_in(input).unwrap(), "<p class=\"a\">é\n</p>");
        assert_eq!(page_in(r#"{"file_path": "/web/index.html", "content": "<p>\u00e"#).unwrap(), "<p>");
        assert_eq!(page_in(r#"{"file_path": "/web/index.html", "content": "<p>\"#).unwrap(), "<p>");
        assert_eq!(page_in(r#"{"content": "<p>", "file_path": "index.html"}"#).unwrap(), "<p>");
        for other in ["", r#"{"file_path": "/web/index.html", "#, r#"{"file_path": "notes.md", "content": "a"}"#] {
            assert_eq!(page_in(other), None, "{other}");
        }
    }

    #[test]
    fn only_agents_that_need_it_get_rules_for_their_tools() {
        assert!(tool_rules(AgentId::Agy, "./tw").contains("Besides ./tw you may only run ls"));
        assert_eq!(windows_note(Shell::of("codex"), "./tw").is_empty(), !cfg!(windows));
    }
}
