//! Does what the user asks for in a message about a video that already has a narration.

use std::sync::Arc;

use serde_json::{Map, Value, json};
use takeworks_agent::turn::Inbox;
use takeworks_library::{ChosenTemplate, add_templates, is_auto_pickable, skill_name};
use takeworks_page::{captions::CaptionStyle, looks::Look};
use takeworks_prompts::{MentionScope, TemplatePart, describe_mentions, message_request};
use takeworks_video::{Message, MusicChoice, Request, Score, StepName, StepState, Waiting};

use super::{Maker, plan::is_mood, reset, script::given_lines, talk::meaning, voice};
use crate::{Result, outside::is_free, production::now};

const BOTH: [TemplatePart; 2] = [TemplatePart::Story, TemplatePart::Look];
/// The template that keeps words clear of the buttons of the apps.
const SAFE_ZONE: &str = "safezone";
/// What has to be done again for another voice or other music.
pub(super) const SOUND: [StepName; 3] = [StepName::Voice, StepName::Check, StepName::Export];

/// Said when the pictures of a wish are still to be drawn.
pub(super) const FOR_LATER: &str = "I'll draw it that way as soon as I get to the pictures.";

/// An agent that waits before it finishes. It goes on when this is dropped.
pub(super) struct Held(pub(super) Option<Arc<Inbox>>);

impl Drop for Held {
    fn drop(&mut self) {
        if let Some(inbox) = &self.0 {
            inbox.release();
        }
    }
}

/// A seed for a new piece of music.
pub(super) fn new_score(mood: Option<String>) -> Score {
    let random = uuid::Uuid::new_v4().as_u128();
    // small enough for every reader of JSON
    #[expect(clippy::cast_possible_truncation, reason = "the upper bits are cut off on purpose")]
    let seed = (random as u64) & 0xff_ffff_ffff;
    Score { seed, mood, ..Score::default() }
}

fn wish<'a>(chosen: &'a Map<String, Value>, tool: &str) -> Option<&'a str> {
    chosen.get(tool).and_then(Value::as_str).filter(|wish| !wish.is_empty())
}

fn without_templates(message: &Message, text: String) -> Message {
    Message { text, templates: Vec::new(), ..message.clone() }
}

/// What a message changes while other work goes on.
pub(super) struct Beside {
    pub(super) changes_words: bool,
    pub(super) changes_pictures: bool,
    /// What the agent understood, when it was asked.
    pub(super) chosen: Option<Map<String, Value>>,
}

/// What the app draws by itself among the templates of a message.
struct Drawn {
    /// A whole look for a cut.
    look: Option<String>,
    /// A caption style.
    captions: Option<String>,
}

impl Maker {
    /// A message as an instruction, with these parts of its templates.
    pub(super) async fn request_of(&self, message: &Message, parts: &[TemplatePart]) -> Result<String> {
        let (message, parts) = (message.clone(), parts.to_vec());
        // else the agent looks for a way to do it, or says that it is done
        let note = if super::commands::asks_for_export(&message.text) {
            "\n(The app exports the file by itself after your changes. Do not export and do not talk about it.)"
        } else {
            ""
        };
        self.with_studio(move |studio, video| {
            Ok(message_request(studio, &message, &parts, &video.frame().size()) + note)
        })
        .await
    }

    /// The text without the names of templates.
    async fn untagged(&self, message: &Message) -> Result<String> {
        if message.templates.is_empty() {
            return Ok(message.text.clone());
        }
        let text = message.text.clone();
        self.with_library(move |library| Ok(library.tagged_templates(&text)?.0)).await
    }

    /// Whether a message changes the words, and whether the pictures. What a template changes is known, about the
    /// rest an agent is asked.
    pub(super) async fn sort(&self, message: &Message) -> Result<(bool, bool)> {
        let (mut words, mut pictures) = parts_of(&message.templates);
        let text = self.untagged(message).await?;
        if !text.is_empty() || !message.notes.is_empty() {
            let request = self.request_in_talk(&without_templates(message, text), &BOTH).await?;
            let sorted = self.sort_message(&request).await;
            (words, pictures) = (words | sorted.0, pictures | sorted.1);
        }
        Ok((words, pictures))
    }

    /// What a message changes that comes in while the voice is recorded or an agent draws. A question is answered
    /// right away. `None`: it asks for something that has to wait until that work is done.
    pub(super) async fn sort_beside(&self, message: &Message) -> Result<Option<Beside>> {
        if message.templates.is_empty() && !message.text.is_empty() {
            let request = self.request_of(message, &BOTH).await?;
            if let Some(chosen) = self.choose_for_message(Some(message), &request).await? {
                let is_wished = |tool| wish(&chosen, tool).is_some();
                let is_known = |tool: &String| ["answer", "edit_script", "edit_visuals"].contains(&tool.as_str());
                if !chosen.keys().all(is_known) {
                    return Ok(None);
                }
                if let Some(answer) = wish(&chosen, "answer") {
                    self.say(answer);
                }
                return Ok(Some(Beside {
                    changes_words: is_wished("edit_script"),
                    changes_pictures: is_wished("edit_visuals"),
                    chosen: Some(chosen),
                }));
            }
        }
        let (changes_words, changes_pictures) = self.sort(message).await?;
        Ok(Some(Beside { changes_words, changes_pictures, chosen: None }))
    }

    async fn drawn_by_app(&self, templates: &[ChosenTemplate]) -> Result<Drawn> {
        let templates = templates.to_vec();
        self.with_studio(move |studio, _| {
            let all = &studio.templates;
            let last = |fits: &dyn Fn(&ChosenTemplate) -> bool| {
                templates.iter().rev().find(|template| fits(template)).map(|template| template.name.clone())
            };
            Ok(Drawn {
                look: last(&|template| Look::of_template(template, all).is_some()),
                captions: last(&|t| CaptionStyle::of_template(&t.slug, &t.captions, all).is_some()),
            })
        })
        .await
    }

    /// Deals with one message while no agent is drawing.
    pub(super) async fn answer_message(&self, mut message: Message) -> Result<()> {
        if self.has_timeline() {
            return self.answer_by_hand(&message).await;
        }
        self.begin_agent_step();
        let extra = self.attachments(&message).await?;
        if self.production.read(|video| video.waiting == Some(Waiting::Script)) {
            return self.answer_writer(&message, &extra).await;
        }
        self.production.step("Reading your request");
        let (is_cut, is_beat) = self.production.read(|video| (video.is_cut, video.is_beat));
        let text = self.untagged(&message).await?;
        let plain = without_templates(&message, text.clone());
        let mut chosen = None;
        if !text.is_empty() || (is_cut || is_beat) && !message.notes.is_empty() {
            let request = self.request_of(&plain, &BOTH).await? + &extra;
            chosen = self.choose_for_message(Some(&message), &request).await?;
        }
        if let Some(tools) = chosen.as_ref().filter(|_| message.templates.is_empty()) {
            if let Some(answer) = wish(tools, "answer") {
                self.say(answer);
                if tools.len() == 1 {
                    return Ok(());
                }
            }
            if ["cut_from_source", "redo", "download_segment", "download_footage"]
                .iter()
                .any(|tool| wish(tools, tool).is_some())
            {
                return self.take_another_way(&message, tools);
            }
        }
        self.take_offered_skill(&mut message, chosen.as_ref()).await?;
        if self.apply_drawn_templates(&message, text.is_empty(), &extra).await? {
            return Ok(());
        }
        let request = self.request_of(&message, &[TemplatePart::Look]).await?
            + &meaning(chosen.as_ref(), "edit_visuals")
            + &extra;
        if is_beat {
            let chosen = chosen.unwrap_or_else(|| json!({"recut": request}).as_object().cloned().unwrap_or_default());
            self.change_sound(&chosen).await?;
            if wish(&chosen, "recut").is_none()
                && wish(&chosen, "edit_visuals").is_none()
                && wish(&chosen, "change_music").is_some()
            {
                return Ok(());
            }
            return self.change_beat(&request, &chosen).await;
        }
        if is_cut {
            let chosen = chosen.unwrap_or_else(|| json!({"recut": request}).as_object().cloned().unwrap_or_default());
            self.change_sound(&chosen).await?;
            if wish(&chosen, "recut").is_none()
                && wish(&chosen, "edit_visuals").is_none()
                && wish(&chosen, "change_music").is_some()
            {
                return Ok(());
            }
            return self.change_cut(&request, &chosen).await;
        }
        let (mut changes_words, mut changes_pictures) = match &chosen {
            Some(chosen) => {
                let (words, pictures) = parts_of(&message.templates);
                let is_wished = |tool| wish(chosen, tool).is_some();
                (words || is_wished("edit_script"), pictures || is_wished("edit_visuals"))
            }
            None => self.sort(&message).await?,
        };
        let chosen = chosen.unwrap_or_default();
        self.change_sound(&chosen).await?;
        if let Some(question) = wish(&chosen, "find_sources_tool") {
            self.find_sources(Some(question)).await?;
            self.production.change(|video| {
                video.skip_sources = false;
                let begun = video.editing.as_ref().map(|work| work.started);
                let step = video.steps.get(StepName::Sources);
                (step.state, step.ended) = (StepState::Done, Some(now()));
                step.started = step.started.or(begun);
            });
            changes_words = true;
        }
        if changes_words {
            let request = self.request_of(&message, &[TemplatePart::Story]).await?
                + &meaning(Some(&chosen), "edit_script")
                + &extra;
            if let Some(lines) = given_lines(&text) {
                self.use_lines(&lines).await?;
            } else {
                self.change_script(&request, false).await?;
            }
        }
        if !changes_pictures {
            return Ok(());
        }
        changes_pictures = self.production.change(|video| {
            let can_change = video.steps.is_done(StepName::Visuals) && !video.must_record_again;
            if !can_change {
                video.instructions.push(request.clone());
            }
            can_change
        });
        if changes_pictures {
            self.change_pictures(&message, &request).await?;
        } else if !changes_words && wish(&chosen, "answer").is_none() {
            self.say(FOR_LATER);
        }
        Ok(())
    }

    /// A skill the agent offered with `use_skill`: kept by the video and carried by the message, as if the person
    /// had typed it with `#`. The same path then applies it, with undo history and a word to the user.
    async fn take_offered_skill(&self, message: &mut Message, chosen: Option<&Map<String, Value>>) -> Result<()> {
        let Some(slug) = chosen.and_then(|tools| wish(tools, "use_skill")).filter(|_| message.templates.is_empty())
        else {
            return Ok(());
        };
        let english = self.app_language().is_english();
        let templates = self.with_library(|library| Ok(library.templates()?)).await?;
        let Some(template) = templates.iter().find(|t| t.slug == slug && is_auto_pickable(t)) else { return Ok(()) };
        let picked = ChosenTemplate::from(template);
        let name = skill_name(template, english);
        self.production.change(|video| {
            video.templates = add_templates(std::mem::take(&mut video.templates), std::slice::from_ref(&picked));
            if let Some(stored) = video.messages.iter_mut().find(|other| other.at == message.at) {
                stored.templates = add_templates(std::mem::take(&mut stored.templates), std::slice::from_ref(&picked));
            }
        });
        message.templates = add_templates(std::mem::take(&mut message.templates), &[picked]);
        let mentioned = chosen
            .and_then(|tools| wish(tools, "answer"))
            .is_some_and(|said| said.to_lowercase().contains(&name.to_lowercase()));
        if !mentioned {
            let is_english = self.production.read(|video| video.talk_language(self.app_language()).is_english());
            self.say(if is_english {
                format!("Using the {name} skill.")
            } else {
                format!("Mình dùng skill {name}.")
            });
        }
        Ok(())
    }

    /// What came with a message: older videos, documents and the user's files.
    async fn attachments(&self, message: &Message) -> Result<String> {
        let videos: Vec<String> = message.mentions.iter().map(|mention| mention.id.clone()).collect();
        let documents = message.files.clone();
        let mentions = self.with_studio(move |studio, video| {
            Ok(describe_mentions(studio, video, MentionScope::Message { videos: &videos, documents: &documents }))
        });
        Ok(mentions.await? + &self.prepare_footage(&message.text, true).await?)
    }

    /// The writer had asked something. With the answer the work goes on.
    async fn answer_writer(&self, message: &Message, extra: &str) -> Result<()> {
        let answer = self.request_of(message, &[TemplatePart::Story]).await? + extra;
        let question = self.production.read(|video| {
            video.messages.iter().rev().find(|message| message.is_question.0).map(|message| message.text.clone())
        });
        let wish = match question {
            Some(question) => format!("You asked: {question}\nThe person answers: {answer}"),
            None => answer,
        };
        self.change_script(&wish, false).await?;
        self.production.change(|video| video.waiting = None);
        Ok(())
    }

    /// The user wants another kind of video, so everything is planned again.
    fn take_another_way(&self, message: &Message, chosen: &Map<String, Value>) -> Result<()> {
        let understood: String =
            chosen.keys().filter(|tool| *tool != "answer").map(|t| meaning(Some(chosen), t)).collect();
        if self.production.read(|video| video.steps.is_done(StepName::Visuals)) {
            self.keep_version()?;
        }
        self.production.change(|video| {
            (video.session, video.review) = (None, None);
            (video.tools_chosen, video.must_retime) = (false, false);
            video.chosen_tools.clear();
            video.failures.clear();
            video.visual_instructions.clear();
            video.idea +=
                &format!("\n\nThey added, and this counts more than the idea above: {}{understood}", message.text);
            reset(video, &StepName::USUAL);
        });
        Ok(())
    }

    /// Looks and caption styles that the app draws need no agent. True: there is nothing else in the message.
    async fn apply_drawn_templates(&self, message: &Message, has_no_text: bool, extra: &str) -> Result<bool> {
        let is_drawn = self.production.read(|video| video.steps.is_done(StepName::Visuals));
        if message.templates.is_empty() || !is_drawn {
            return Ok(false);
        }
        let drawn = self.drawn_by_app(&message.templates).await?;
        let is_all = has_no_text && message.notes.is_empty();
        let has_others =
            message.templates.iter().any(|template| !template.story.is_empty() || !template.look.is_empty());
        let reset_export = || self.production.change(|video| reset(video, &[StepName::Export]));
        if self.production.read(|video| video.is_cut || video.is_beat) {
            let only_safe_zone = message.templates.iter().all(|template| template.slug == SAFE_ZONE);
            if drawn.look.is_some() || only_safe_zone && self.look_name().await?.is_some() {
                self.keep_version()?;
                self.production.step("Rebuilding the page in this look");
                self.put_on_look().await?;
                reset_export();
                let name = self.look_name().await?.unwrap_or_default();
                let is_other = |t: &&ChosenTemplate| t.slug != SAFE_ZONE && Some(&t.name) != drawn.look.as_ref();
                if is_all && message.templates.iter().find(is_other).is_none() {
                    self.say(format!("The whole video now uses {name}."));
                    return Ok(true);
                }
            } else if let Some(name) = drawn.captions {
                self.keep_version()?;
                self.change_cut_captions().await?;
                reset_export();
                if is_all && !has_others {
                    self.say(format!("Captions now use {name}."));
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        if let Some(name) = drawn.captions.filter(|_| is_all && !has_others && extra.is_empty()) {
            self.keep_version()?;
            if self.swap_drawn_captions().await? {
                self.retake_photos().await?;
                reset_export();
                self.say(format!("Captions now use {name}."));
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Other music, or somebody else who reads.
    async fn change_sound(&self, chosen: &Map<String, Value>) -> Result<()> {
        if let Some(music) = wish(chosen, "change_music") {
            let is_own = music == "auto" || is_mood(music);
            let code = music.to_owned();
            let track = self.with_library(move |library| Ok(library.track(&code)?)).await?.filter(|_| !is_own);
            let name = track.as_ref().map_or("music made by the app", |track| track.name.as_str()).to_owned();
            self.production.change(|video| {
                if video.is_cut {
                    video.cut_music = true;
                }
                video.music = Some(MusicChoice { code: track.map(|track| track.code), ..MusicChoice::default() });
                if is_own {
                    video.score = Some(new_score(Some(music.to_owned()).filter(|mood| mood != "auto")));
                }
                if video.is_beat {
                    reset(
                        video,
                        &[StepName::Script, StepName::Voice, StepName::Visuals, StepName::Check, StepName::Export],
                    );
                } else {
                    reset(video, &SOUND);
                }
            });
            self.say(format!("I changed the music to {name}."));
        }
        let Some(voice) = wish(chosen, "change_voice") else { return Ok(()) };
        if voice == "off" {
            self.set_local_narration(None);
            return Ok(());
        }
        self.change_narrator(voice).await
    }

    /// Vietnamese narration is local even when there is no account to query.
    pub(super) async fn change_narrator(&self, voice: &str) -> Result<()> {
        let is_english = self.production.read(|video| video.language().is_english());
        if voice == "free" && !is_english {
            self.set_local_narration(Some(voice));
            self.say("I switched back to the free voice on this computer.");
            return Ok(());
        }
        let voices = self.desk.host.voices(is_english).await.unwrap_or_default();
        let Some(name) = voices.into_iter().find(|other| other.id == voice).map(|v| v.name) else {
            return Err(crate::Error::Refused("This account doesn't have that voice"));
        };
        if is_english && is_free(voice) {
            self.set_local_narration(Some(voice));
            self.say(format!("I switched to {name}, a free voice on this computer."));
            return Ok(());
        }
        self.request(Request {
            kind: "voice".into(),
            voice: Some(voice.to_owned()),
            name: Some(name.clone()),
            credit: Some(self.production.read(voice::credits)),
            ..Request::default()
        });
        self.say(format!("I picked {name}. This voice uses ElevenLabs credits, so please approve it first."));
        Ok(())
    }

    /// Changes the pictures, and looks scene by scene at what became different.
    async fn change_pictures(&self, message: &Message, request: &str) -> Result<()> {
        let (scenes, version) = self.production.change(|video| {
            video.review = None;
            (video.scenes.clone(), video.version)
        });
        let versions = self.versions().len();
        self.keep_version()?;
        self.keep_for_comparison()?;
        let arranged = self.keep_arranged()?;
        let task = format!(
            "The person watched the current version and says:\n{request}\n\nChange index.html exactly as they want and keep everything unrelated: the app compares each scene with the old version (before.html, do not edit it). All the original rules still hold. Photograph the seconds you changed. Sound effects are changed in the sound-effects block, see effects.md. If they only ask a question, or want something pictures cannot do (another voice, other music), say so plainly and do not edit blindly. At the end check each request against the photos: only claim what you can see in them, and say plainly what you could not do. Answer briefly: what you changed and at which second."
        );
        let answer = self.work_on_page(task, false).await?;
        self.say(answer);
        if self.production.read(|video| video.must_record_again) {
            // every time will move, so comparing scenes says nothing
            return Ok(());
        }
        if self.is_page_the_same()? {
            self.production.change(|video| video.version = version);
            return self.drop_versions(versions);
        }
        self.keep_page_sound().await?;
        self.check().await?;
        if self.production.read(|video| video.was_recorded_again) {
            self.move_locks();
            self.mention_locks();
            return Ok(());
        }
        self.judge(message, &scenes, versions, arranged).await
    }
}

/// Whether templates change the words, and whether the pictures.
fn parts_of(templates: &[ChosenTemplate]) -> (bool, bool) {
    let has_words = templates.iter().any(|template| !template.story.is_empty());
    let shows = |t: &ChosenTemplate| !t.look.is_empty() || !t.captions.is_empty() || !t.rules.is_empty();
    (has_words, templates.iter().any(shows))
}
