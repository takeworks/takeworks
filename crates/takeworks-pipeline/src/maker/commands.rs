//! What the user does with a click. Each command either starts something or says why it cannot be done now.

use std::{fs, path::PathBuf, sync::LazyLock};

use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_library::{ChosenTemplate, add_templates};
use takeworks_page::edits;
use takeworks_prompts::{add_documents, wants_3d};
use takeworks_sources::asks_for_globe;
use takeworks_video::{
    Frame, Message, Mode, MusicChoice, Note, Picture, StepName, Truthy, Video, Waiting, check_target, file_to_open,
};

use super::{
    Maker,
    message::{SOUND, new_score},
    reset,
    script::{changed_sentences, set_recorded_words},
};
use crate::{
    Error, Result, answer,
    text::{typed, typed_line},
};

/// The longest a message may be.
const LONGEST: usize = 4000;
/// Notes pinned to the picture in one message.
const MOST_NOTES: usize = 20;
/// A longer message is about more than the frame.
const SHORT_WISH: usize = 90;

static WANTS: LazyLock<Regex> = LazyLock::new(|| {
    let words = r"(?i)\b(làm|đổi|xuất|chuyển|muốn|cho tôi|thêm|make|turn|export|convert|change|want|need|create)\b";
    Regex::new(words).expect("the pattern is right")
});

/// "xuất" alone is also a part of other words: "xuất hiện" means "appear".
static EXPORT: LazyLock<Regex> = LazyLock::new(|| {
    let vietnamese = r"(?:^|\b(?:rồi|xong|và|thì|hãy)\s+)xuất(?:\s+(?:ra|luôn|đi|nhé|giúp|cho|lại)\b|\s*[.,!;]|\s*$)|\bxuất\s+(?:ra\s+)?(?:video|file|mp4|bản)\b";
    Regex::new(&format!(r"(?i)\bexport\b|{vietnamese}")).expect("the pattern is right")
});
static NO_EXPORT: LazyLock<Regex> = LazyLock::new(|| {
    let words = r"(?i)\b(don.?t|do not|not|never|without|before|last|how|đừng|chưa|không cần|khoan|trước khi)\b";
    Regex::new(words).expect("the pattern is right")
});
static POLITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(can you|could you|would you|please|được không|được k)\b").expect("the pattern is right")
});

fn text(input: &Value, field: &str) -> String {
    input.as_object().map(|input| answer::text(input, field, usize::MAX)).unwrap_or_default()
}

fn number(input: &Value, field: &str) -> Option<f64> {
    input[field].as_f64()
}

/// Does nothing but say why.
fn refuse<T>(reason: &'static str) -> Result<T> {
    Err(Error::Refused(reason))
}

impl Maker {
    /// Does what a button of the interface asks for. `input` is what came with it.
    pub async fn command(&self, name: &str, input: &Value) -> Result<()> {
        if matches!(name, "approve" | "mode") && self.production.read(|video| video.waiting == Some(Waiting::Voice)) {
            return refuse("Answer this in the agent’s card");
        }
        // the others start something or stop it, or have a line of their own
        let has_to_wait = !matches!(name, "stop" | "timeline" | "learn" | "package" | "request");
        let _turn = if has_to_wait { Some(self.production.command.lock().await) } else { None };
        match name {
            "message" => self.send_message(input).await,
            "script" => self.edit_script(input),
            "request" => self.answer_request(input).await,
            "steps" => self.do_one_step(input),
            "approve" => {
                if self.production.change(|video| video.waiting.take()).is_some() {
                    self.production.change(|video| video.changed.clear());
                    self.start();
                }
                Ok(())
            }
            "next" => {
                if self.production.read(|v| v.fill_in_skill.is_some()) && !self.has_page() {
                    self.start_fill_in();
                } else {
                    self.start();
                }
                Ok(())
            }
            "stop" => {
                self.stop();
                Ok(())
            }
            "mode" => {
                self.set_mode(&text(input, "mode"));
                Ok(())
            }
            "learn" => match text(input, "do").as_str() {
                "start" => self.learn(),
                "stop" => {
                    self.stop_learning();
                    Ok(())
                }
                "dismiss" => {
                    self.dismiss_lesson();
                    Ok(())
                }
                "undo" => self.undo_lesson().await,
                "save" => self.keep_lesson(&input["lines"]).await,
                _ => refuse("No such command"),
            },
            "remember" => self.remember(input).await,
            "export" => self.ask_for_export(input),
            "package" => self.start_package(),
            "save_copy" => self.save_another_copy(input).await,
            "lock" => self.lock(input),
            "edits" => self.edit_by_hand(input),
            "fill_in" => {
                let values = input["values"].as_object().cloned().unwrap_or_default();
                self.update_fill_in(values).await
            }
            "rename" => {
                let name = typed_line(&text(input, "name"), 80);
                if name.is_empty() {
                    return refuse("The name is empty");
                }
                self.production.change(|video| video.name = name);
                Ok(())
            }
            "project" => self.move_to_project(&text(input, "project")).await,
            "narration" => self.narration(input).await,
            "eleven_voice" => self.choose_voice(input).await,
            "music" => self.choose_music(input).await,
            "citations" => {
                if self.production.read(|video| video.sources.is_empty()) {
                    return refuse("This video has no sources to match");
                }
                self.cite();
                Ok(())
            }
            "restore_voice" => {
                self.refuse_while_running("The agent is working. Change it when it's done")?;
                self.restore_voice()?;
                self.say("Back to the previous voice and the visuals made for it. I'm checking this version again.");
                self.start();
                Ok(())
            }
            "accept" => {
                self.production.change(|video| video.review = None);
                self.forget_page_sound();
                Ok(())
            }
            "discard" => self.discard_change(),
            "undo" => self.go_back(),
            "timeline" => self.edit_timeline(input).await,
            _ => refuse("No such command"),
        }
    }

    fn refuse_while_running(&self, reason: &'static str) -> Result<()> {
        if self.production.is_running() { refuse(reason) } else { Ok(()) }
    }

    // ---- the conversation

    async fn send_message(&self, input: &Value) -> Result<()> {
        if self.production.read(|video| video.by_hand && video.fill_in_skill.is_some()) {
            return refuse("This video is made with the form next to it");
        }
        let mut words = typed(&text(input, "text"), LONGEST);
        let music_code = text(input, "music_code");
        let attached_track = self.find_track(&music_code).await?;
        let notes = input["notes"].as_array().into_iter().flatten().take(MOST_NOTES);
        let notes: Vec<Note> = notes.filter_map(|note| Note::deserialize(note).ok()).map(known_fields).collect();
        let tagged = words.clone();
        let mut templates = self.with_library(move |library| Ok(library.tagged_templates(&tagged)?.1)).await?;
        let app = self.app_language();
        let (wants_globe, wants_depth) = (asks_for_globe(&words), wants_3d(&words, &[], app));
        let sent = input["documents"].clone();
        let (pictures, files, is_recorded) = self.production.change(|video| {
            video.use_3d |= wants_depth;
            if wants_globe {
                (video.globe_asked, video.satellite_tried) = (true, false);
            }
            if let Some((code, _)) = &attached_track {
                video.music = Some(MusicChoice { code: Some(code.clone()), ..MusicChoice::default() });
                if video.is_cut {
                    video.cut_music = true;
                }
            }
            let (documents, files) = add_documents(std::mem::take(&mut video.documents), &sent);
            video.documents = documents;
            let is_sent = |picture: &&Picture| {
                input["pictures"].as_array().into_iter().flatten().any(|file| *file == *picture.file)
            };
            (video.pictures.iter().filter(is_sent).cloned().collect::<Vec<_>>(), files, video.recorded)
        });
        if is_recorded {
            // what somebody really said is not told in another way
            templates = templates.into_iter().filter_map(without_story).collect();
        }
        let is_vietnamese = !self.production.read(|video| video.talk_language(app)).is_english();
        if let Some((_, name)) = &attached_track
            && words.is_empty()
            && notes.is_empty()
            && pictures.is_empty()
            && files.is_empty()
        {
            words = if is_vietnamese { format!("Dùng bài nhạc {name}.") } else { format!("Use the song {name}.") };
        }
        if !files.is_empty() && words.is_empty() {
            words =
                if is_vietnamese { "Dùng tài liệu này trong video." } else { "Use this document in the video." }.into();
        }
        let mut video = self.video();
        let mentions = self.desk.mention(&mut video, &words)?;
        if words.is_empty() && notes.is_empty() && pictures.is_empty() {
            return refuse("Nothing to send yet");
        }
        let is_only_words = notes.is_empty() && pictures.is_empty() && files.is_empty() && mentions.is_empty();
        if is_only_words && words.chars().count() < SHORT_WISH && WANTS.is_match(&words) {
            let frame = Frame::requested(&words).filter(|frame| *frame != video.frame());
            if let Some(frame) = frame {
                return self.answer_with_frame(frame, words).await;
            }
        }
        if asks_for_export(&words) {
            self.production.change(|video| video.wants_export = true);
        }
        if !pictures.is_empty() && words.is_empty() && notes.is_empty() {
            words = if is_vietnamese {
                "Dùng ảnh này trong video, chỗ nào hợp nhất."
            } else {
                "Use this image in the video where it fits best."
            }
            .into();
        }
        self.production.change(|now| {
            now.mentions = video.mentions;
            now.review = None;
            now.templates = add_templates(std::mem::take(&mut now.templates), &templates);
        });
        self.add_own_message(Message {
            text: words,
            notes,
            templates,
            pictures,
            mentions,
            files,
            is_unread: Truthy(true),
            ..Message::default()
        });
        self.production.change(export_again);
        // when an agent is at work, the message reaches it there
        self.start();
        Ok(())
    }

    /// "Make it 16:9" needs no agent.
    async fn answer_with_frame(&self, frame: Frame, words: String) -> Result<()> {
        let changed = self.use_frame(frame.code).await?;
        if asks_for_export(&words) {
            // the file of the new shape, not of this video
            changed.production.change(|video| video.wants_export = !video.steps.is_done(StepName::Export));
        }
        self.add_own_message(Message { text: words, ..Message::default() });
        self.say(if self.has_timeline() {
            format!("The video is now {}.", frame.ratio())
        } else if changed.production.id() == self.production.id() {
            format!("Got it, I'll draw it in {}.", frame.ratio())
        } else {
            let name = changed.production.read(|video| video.name.clone());
            format!("The {} version is its own video, called “{name}”.", frame.ratio())
        });
        Ok(())
    }

    fn edit_script(&self, input: &Value) -> Result<()> {
        let sent = input["script"].as_array().into_iter().flatten();
        let mut lines: Vec<String> = sent.map(|line| typed_line(line.as_str().unwrap_or_default(), 400)).collect();
        let is_recorded = self.production.read(|video| video.recorded);
        if !is_recorded {
            lines.retain(|line| !line.is_empty());
        }
        if lines.iter().all(String::is_empty) {
            return Err(Error::EmptyScript);
        }
        self.production.read(|video| {
            if is_recorded && lines.len() != video.script.len() {
                return refuse("Can't add a line that isn't in the recording");
            }
            if lines != video.script && !video.steps.is_done(StepName::Script) {
                return refuse("The agent is writing the script. Edit it in a moment");
            }
            Ok(())
        })?;
        if self.production.read(|video| video.script == lines) {
            return Ok(());
        }
        // the lines it was changed from are others now: another window or the agent was faster
        let is_behind = |base: &Vec<Value>| self.production.read(|video| *base != video.script);
        if input["base"].as_array().is_some_and(is_behind) {
            return refuse("The script changed in the meantime. Look at it and change it again");
        }
        let has_to_wait = self.production.change(|video| {
            let old = video.script.clone();
            if is_recorded {
                set_recorded_words(video, lines)?;
            } else {
                video.script = lines;
            }
            video.changed = changed_sentences(&old, &video.script);
            video.must_record_again = video.steps.has_begun(StepName::Voice);
            Ok::<_, Error>(video.waiting == Some(Waiting::Script))
        })?;
        if !has_to_wait {
            self.start();
        }
        Ok(())
    }

    /// The answer to a question with buttons.
    async fn answer_request(&self, input: &Value) -> Result<()> {
        let is_approved = input["approved"] == true;
        let code = text(input, "code");
        let request = self.production.read(|video| video.request.clone()).filter(|request| request.code == code);
        let Some(request) = request else { return refuse("This request is no longer open") };
        match request.kind.as_str() {
            // the agent waits for it at the other end
            "tools" | "folder" => {
                if request.kind == "folder"
                    && is_approved
                    && let Some(folder) = request.name.as_deref()
                {
                    let folder = std::path::PathBuf::from(folder);
                    self.with_library(move |library| Ok(library.allow_folder(&folder)?)).await?;
                }
                self.production.change(|video| {
                    if let Some(request) = &mut video.request {
                        request.answered = Some(is_approved);
                    }
                });
            }
            "first_voice" => {
                self.production.change(|video| {
                    (video.request, video.waiting) = (None, None);
                    if is_approved {
                        video.voice_approved = true;
                    } else {
                        video.silent = true;
                    }
                });
                if !is_approved {
                    self.say("You’d rather not spend credits, so I’m making a version with text and music only.");
                }
                self.start();
            }
            _ => {
                if is_approved {
                    let reverb = self.production.read(|video| video.reverb);
                    self.choose_voice(&json!({"id": request.voice, "reverb": reverb})).await?;
                }
                self.production.change(|video| video.request = None);
                if !is_approved {
                    self.say("I kept the current voice.");
                }
            }
        }
        Ok(())
    }

    /// The answer to "remember this for next time?".
    async fn remember(&self, input: &Value) -> Result<()> {
        const SHARED: &str = "*";
        fn taste(video: &mut Video, at: Option<f64>) -> Option<&mut takeworks_video::Taste> {
            let message =
                video.messages.iter_mut().find(|message| Some(message.at) == at && message.remember.is_some());
            message?.remember.as_mut()
        }
        let at = number(input, "t");
        let mut video = self.video();
        let Some(old) = taste(&mut video, at).cloned() else { return refuse("That suggestion is gone") };
        let (place, asks_again) = (text(input, "waiting"), input["again"] == true);
        let (new_place, words, name) = (place.clone(), old.text.clone(), video.name.clone());
        let line = self
            .with_library(move |library| {
                let project = |place: &str| Some(place.to_owned()).filter(|place| place != SHARED);
                if let (Some(place), Some(line)) = (&old.place, &old.line) {
                    library.forget_rule(project(place).as_deref(), line)?;
                }
                if new_place.is_empty() || asks_again {
                    return Ok(None);
                }
                Ok(Some(library.remember_rule(project(&new_place).as_deref(), &words, &name)?))
            })
            .await?;
        self.production.change(|video| {
            if let Some(taste) = taste(video, at) {
                taste.st = if asks_again { "ask" } else { "done" }.into();
                (taste.place, taste.line) = (Some(place), line);
            }
        });
        self.desk.productions.events.send(json!({"projects": 1}));
        Ok(())
    }

    // ---- the steps

    /// Does exactly one step and stops. What depends on it has to be done again.
    fn do_one_step(&self, input: &Value) -> Result<()> {
        let wanted = StepName::parse(&text(input, "steps"));
        let is_running = self.production.is_running();
        let instructions = typed(&text(input, "instructions"), 2000);
        self.production.change(|video| {
            let all = if video.recorded { StepName::RECORDED } else { StepName::USUAL };
            let Some(step) = wanted.filter(|step| all.contains(step)) else { return refuse("No such step") };
            if is_running {
                return refuse("The agent is working. Try again when it finishes");
            }
            if video.waiting.is_some() || video.request.is_some() {
                return refuse("Waiting for an answer in the app");
            }
            let needed = match step {
                StepName::Voice => Some((StepName::Script, "The script has to be there first")),
                StepName::Visuals => Some((StepName::Voice, "The voice or its timing has to be there first")),
                StepName::Check => Some((StepName::Visuals, "The visuals have to be there first")),
                StepName::Export => Some((StepName::Check, "The video has to pass its check first")),
                _ => None,
            };
            if let Some((_, reason)) = needed.filter(|(needed, _)| !video.steps.is_done(*needed)) {
                return refuse(reason);
            }
            match step {
                StepName::Sources => video.skip_sources = false,
                StepName::Script if !video.steps.is_done(StepName::Sources) => video.skip_sources = true,
                // when there are pictures, only their times move
                StepName::Voice if video.steps.is_done(StepName::Visuals) => video.must_retime = true,
                _ => {}
            }
            if matches!(step, StepName::Sources | StepName::Script | StepName::Visuals) {
                video.must_retime = false;
            }
            if !instructions.is_empty() {
                match step {
                    StepName::Visuals => video.instructions.push(instructions),
                    StepName::Sources | StepName::Script => video.idea += &format!("\n{instructions}"),
                    _ => {}
                }
            }
            let from = all.iter().position(|other| *other == step).unwrap_or_default();
            reset(video, if step == StepName::Sources { &all[from..=from] } else { &all[from..] });
            (video.until, video.review, video.tools_chosen) = (Some(step), None, true);
            video.wants_export = step == StepName::Export;
            Ok(())
        })?;
        self.start();
        Ok(())
    }

    fn set_mode(&self, mode: &str) {
        let mode = match mode {
            "auto" => Mode::Auto,
            "together" => Mode::Together,
            _ => return,
        };
        let goes_on = self.production.change(|video| {
            video.mode = mode;
            if mode == Mode::Auto {
                video.waiting = None;
            }
            mode == Mode::Auto && !video.steps.is_done(StepName::Export) && video.error.is_none()
        });
        if goes_on {
            self.start();
        }
    }

    // ---- the finished file

    fn ask_for_export(&self, input: &Value) -> Result<()> {
        self.refuse_while_running("The agent is working. Export when it's done")?;
        // nobody checks what the user made by hand
        let (is_checked, is_by_hand) =
            self.production.read(|video| (video.steps.is_done(StepName::Check), video.by_hand));
        let is_built = if is_by_hand { self.has_page() } else { is_checked };
        if is_built && self.is_from_timeline() || self.has_timeline() && !self.has_page() {
            self.check_timeline()?;
        } else if !is_built {
            return refuse("The video isn't built yet");
        }
        let target = text(input, "save_to");
        if !target.is_empty() {
            check_target(&target)?;
        }
        self.production.change(|video| {
            video.save_to = Some(target).filter(|target| !target.is_empty());
            (video.saved, video.wants_export) = (None, true);
            reset(video, &[StepName::Export]);
        });
        self.start();
        Ok(())
    }

    async fn save_another_copy(&self, input: &Value) -> Result<()> {
        if self.production.is_running() || !self.is_exported() {
            return refuse("The video isn't built yet");
        }
        let target = text(input, "save_to");
        check_target(&target)?;
        self.save_copy(target).await
    }

    /// The file to open for the user.
    pub fn file_to_open(&self) -> Result<PathBuf> {
        file_to_open(&self.desk.videos, &self.video()).ok_or(Error::Refused("The video file is gone. Export it again."))
    }

    /// The folder for other editors.
    pub fn package_folder(&self) -> Result<PathBuf> {
        let name = self.production.read(|video| video.package.as_ref()?.folder.clone());
        let name = name.filter(|name| !name.contains(['/', '\\']) && !name.starts_with('.') && !name.is_empty());
        let folder = name.map(|name| self.production.folder().join(name)).filter(|folder| folder.is_dir());
        folder.ok_or(Error::Refused("The folder is gone. Create it again"))
    }

    /// Moves the whole video to the Trash of the computer, so that a mistake can be undone.
    pub fn remove(&self) -> Result<()> {
        let is_packed = self.production.read(|video| video.package.as_ref().is_some_and(|p| p.st == "running"));
        if self.production.is_running() || is_packed {
            return refuse("This video is still being made. Stop it first, then delete");
        }
        self.production.stop_copies.notify_waiters();
        self.production.stop_captions.notify_waiters();
        if !self.desk.host.trash(&self.production.folder()) {
            return refuse("Could not move the video to the Trash");
        }
        self.desk.productions.forget(self.production.id());
        Ok(())
    }

    // ---- the pictures

    fn lock(&self, input: &Value) -> Result<()> {
        let index = input["i"].as_u64().and_then(|index| usize::try_from(index).ok());
        let is_locked = input["enabled"].as_bool().unwrap_or(input["enabled"] == 1);
        self.production.change(|video| {
            let Some(scene) = index.and_then(|index| video.scenes.get(index)) else { return refuse("No such scene") };
            let mark = scene.mark();
            video.locked.retain(|locked| !locked.is_same(&mark));
            if is_locked {
                video.locked.push(mark);
            }
            Ok(())
        })
    }

    /// Edits on the picture are saved at once and need no agent. The export takes new photos of the scenes.
    fn edit_by_hand(&self, input: &Value) -> Result<()> {
        self.refuse_while_running("The agent is working. Edit once it’s done")?;
        let pictures = self.production.read(|video| {
            if video.review.is_some() {
                return refuse("Keep or discard the edit first");
            }
            if !video.steps.is_done(StepName::Visuals) {
                return refuse("The video isn't built yet");
            }
            Ok(video.pictures.iter().map(|picture| picture.file.clone()).collect::<Vec<_>>())
        })?;
        let there = self.production.read(|video| json!(video.manual_edits));
        let edits = edits::check(&edits::join(&input["edits"], &input["base"], &there), &pictures)?;
        if self.production.read(|video| video.manual_edits == edits) {
            return Ok(());
        }
        self.production.change(|video| {
            (video.manual_edits, video.new_edits) = (edits, true);
            export_again(video);
        });
        self.attach_edits()?;
        self.renew_small_pictures();
        Ok(())
    }

    /// Takes the last change back that waits for the user's yes.
    fn discard_change(&self) -> Result<()> {
        self.refuse_while_running("The agent is working. Remove it when it's done")?;
        let review = self.production.read(|video| video.review.as_ref().map(|review| (review.before, review.timeline)));
        let Some((before, timeline)) = review else { return refuse("No edit is waiting") };
        self.return_to_kept(before)?;
        let is_whole = self.take_back_agent_step(timeline)?;
        self.production.change(|video| reset(video, &[StepName::Check, StepName::Export]));
        self.say(if is_whole {
            "Edit discarded. The video is back as it was."
        } else {
            "Edit discarded. The scenes are back as they were. The timeline was changed again since, so it stays as it is."
        });
        self.start();
        Ok(())
    }

    /// Goes back to the page before the last change.
    fn go_back(&self) -> Result<()> {
        self.refuse_while_running("The agent is working. Go back when it's done")?;
        let Some(last) = self.versions().pop() else { return refuse("There is no earlier version") };
        fs::rename(last, self.production.web().join("index.html"))?;
        self.production.change(|video| {
            video.version += 1;
            (video.review, video.session) = (None, None);
            reset(video, &[StepName::Check, StepName::Export]);
        });
        self.say("Back to the previous version. I'm checking it again.");
        self.start();
        Ok(())
    }

    /// How many older versions there are.
    pub fn version_count(&self) -> usize {
        self.versions().len()
    }

    // ---- voice, music and project

    async fn move_to_project(&self, id: &str) -> Result<()> {
        let project = Some(id.to_owned()).filter(|id| !id.is_empty());
        if let Some(id) = project.clone()
            && self.with_library(move |library| Ok(library.project(&id)?)).await?.is_none()
        {
            return refuse("No such project");
        }
        self.production.change(|video| video.project = project);
        Ok(())
    }

    /// None turns speech off. A local choice must also override the project's paid voice.
    pub(super) fn set_local_narration(&self, id: Option<&str>) {
        self.production.change(|video| {
            video.silent = id.is_none();
            if let Some(id) = id {
                video.eleven_voice = None;
                if video.language().is_english() {
                    video.english_voice = Some(id.to_owned());
                }
            }
            if let Some(style) = &mut video.style {
                style.voice_set = true;
            }
            for (tool, step) in &mut video.chosen_tools {
                if *step == StepName::Voice {
                    *tool = if video.silent { "no_voice" } else { "record_voice_tool" }.into();
                }
            }
            if video.steps.is_done(StepName::Visuals) {
                video.must_retime = true;
                reset(video, &[StepName::Visuals]);
            }
            reset(video, &SOUND);
        });
    }

    async fn narration(&self, input: &Value) -> Result<()> {
        self.refuse_while_running("The agent is working. Change the voice when it's done")?;
        let video = self.video();
        if video.by_hand || video.recorded || video.voice_swapped || video.is_cut || video.is_beat {
            return refuse("Only scripted videos support narration changes");
        }
        if video.waiting.is_some() || video.request.is_some() || video.review.is_some() {
            return refuse("Waiting for an answer in the app");
        }
        if !video.steps.is_done(StepName::Script) {
            return refuse("The script has to be there first");
        }
        let id = text(input, "id");
        if id == "off" {
            self.set_local_narration(None);
        } else {
            self.change_narrator(&id).await?;
            if self.production.read(|v| v.request.is_some()) {
                return Ok(());
            }
        }
        self.start();
        Ok(())
    }

    /// Another ElevenLabs voice, with its echo and the music in one go.
    async fn choose_voice(&self, input: &Value) -> Result<()> {
        self.refuse_while_running("The agent is working. Change the voice when it's done")?;
        if self.production.read(|video| video.recorded || video.voice_swapped) {
            return refuse("This video uses your own recording");
        }
        let is_english = self.production.read(|video| video.language().is_english());
        let id = text(input, "id");
        let voices = self.desk.host.voices(is_english).await.unwrap_or_default();
        let Some(voice) = voices.into_iter().find(|voice| voice.id == id) else {
            return refuse("This account doesn't have that voice");
        };
        let track = self.find_track(&text(input, "music")).await?;
        let reverb = number(input, "reverb");
        let mut told = format!("Change the voice to {}", voice.name);
        if reverb.is_some() {
            told += ", with echo";
        }
        if let Some((_, name)) = &track {
            told += &format!(", music {name}");
        }
        self.production.change(|video| {
            if is_english {
                video.english_voice = Some(id.clone());
            }
            (video.eleven_voice, video.silent, video.reverb, video.review) = (Some(id), false, reverb, None);
            if let Some(style) = &mut video.style {
                style.voice_set = true;
            }
            if let Some((code, _)) = track {
                video.music = Some(MusicChoice { code: Some(code), ..MusicChoice::default() });
            }
            reset(video, &SOUND);
        });
        self.add_own_message(Message { text: told, ..Message::default() });
        self.start();
        Ok(())
    }

    /// Code and name of a song. `None` when no code is given.
    async fn find_track(&self, code: &str) -> Result<Option<(String, String)>> {
        if code.is_empty() {
            return Ok(None);
        }
        let code = code.to_owned();
        let track = self.with_library(move |library| Ok(library.track(&code)?)).await?;
        track.map_or(refuse("No such track"), |track| Ok(Some((track.code, track.name))))
    }

    async fn choose_music(&self, input: &Value) -> Result<()> {
        self.refuse_while_running("The agent is working. Change the music when it's done")?;
        let track = self.find_track(&text(input, "code")).await?;
        let name = track.as_ref().map_or("music made by the app", |(_, name)| name).to_owned();
        let drop_at = number(input, "drop_at").filter(|_| track.is_some());
        self.production.change(|video| {
            if track.is_none() {
                video.score = Some(new_score(None));
            }
            if video.is_cut {
                video.cut_music = true;
            }
            video.music = Some(MusicChoice { code: track.map(|(code, _)| code), drop_at, ..MusicChoice::default() });
            // a beat montage re-analyzes its song and re-cuts; other videos only remix
            if video.is_beat && video.steps.is_done(StepName::Script) {
                reset(
                    video,
                    &[StepName::Script, StepName::Voice, StepName::Visuals, StepName::Check, StepName::Export],
                );
                video.review = None;
            } else if video.steps.is_done(StepName::Voice) {
                reset(video, &SOUND);
                video.review = None;
            }
        });
        self.add_own_message(Message { text: format!("Change the music: {name}"), ..Message::default() });
        self.start();
        Ok(())
    }
}

/// Whether a message asks for the finished file, as in "make it red, then export".
pub(super) fn asks_for_export(text: &str) -> bool {
    text.split_inclusive(['.', '!', '?', '\n', ';']).any(|sentence| {
        EXPORT.is_match(sentence)
            && !NO_EXPORT.is_match(sentence)
            && (!sentence.trim_end().ends_with('?') || POLITE.is_match(sentence))
    })
}

/// The finished file does not show the video any more.
fn export_again(video: &mut Video) {
    if video.steps.is_done(StepName::Export) {
        reset(video, &[StepName::Export]);
    }
}

/// A note without anything the interface does not send.
fn known_fields(note: Note) -> Note {
    Note { other: serde_json::Map::new(), ..note }
}

/// The part of a template that is not about telling.
fn without_story(template: ChosenTemplate) -> Option<ChosenTemplate> {
    let shows = !template.look.is_empty() || !template.captions.is_empty() || !template.rules.is_empty();
    shows.then(|| ChosenTemplate { story: String::new(), ..template })
}

#[cfg(test)]
mod tests {
    use super::asks_for_export;

    #[test]
    fn a_message_can_ask_for_the_file() {
        for text in [
            "Make the captions big. Then export.",
            "export it",
            "Can you export this?",
            "Export when it's done",
            "Đổi chữ sang đỏ rồi xuất",
            "xuất video luôn",
            "chữ to hơn, xong xuất ra giúp tôi",
        ] {
            assert!(asks_for_export(text), "{text}");
        }
        for text in [
            "Make the glass blue",
            "Don't export yet",
            "How do I export?",
            "Use the colors of the last export",
            "cho chữ xuất hiện chậm hơn",
            "chữ hiện rồi xuất hiện thêm số",
            "đừng xuất vội",
            "nhà sản xuất",
        ] {
            assert!(!asks_for_export(text), "{text}");
        }
    }
}
