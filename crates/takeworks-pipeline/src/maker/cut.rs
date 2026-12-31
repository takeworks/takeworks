//! Videos cut from a longer one: how they are drawn, changed and told about.

use std::fmt::Write;

use serde_json::{Map, Value};
use takeworks_page::looks::Look;
use takeworks_prompts::PHOTO_COMMAND;
use takeworks_video::{StepName, Video};

use super::{Maker, choose::is_same_cut, reset, visuals::wishes};
use crate::Result;

/// Seconds as `4:05`.
pub(super) fn clock(seconds: f64) -> String {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a time in a video")]
    let s = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (s / 3600, s / 60 % 60, s % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

impl Maker {
    /// Everything the agent has to know to draw on a cut.
    pub(super) fn rules_for_a_cut(&self) -> Result<String> {
        let program = self.helper(self.agent()?);
        let video = self.video();
        let language = video.talk_language(self.app_language()).name();
        let spoken = video.language().name();
        Ok(format!(
            r#"You do the graphics for a video cut from real footage, called "{}", {}, {:.3} seconds long. index.html already exists and works. Read narration.json for every sentence and the second of every word.

What is there
- #tw-frame is the frame that holds the footage, #tw-footage inside it is the original picture. Each .clip[data-label] is a scene, .clip.cap a caption, .subheading a title, #tw-board the summary board. All turn on and off by data-start and data-duration. All movement is in ONE timeline, tl.
You may
- Zoom, move, blur or shrink #tw-frame with tl. Lay SVG drawings, words, charts and arrows over the footage. Insert an illustration that covers the footage while the sound goes on: add an element with class="clip", data-start and data-duration, placed before the captions.
- Everything you add that a person would call by a name (the arrow, the chart, a title) gets a short data-name in {spoken}, on the one element that holds all of it: the person sees these names in the editor. No data-name on scenes, captions, backgrounds or small parts.
You may not
- Touch footage.mp4, the video tag, the canvas, the SourceFilm script or the times of existing scenes: the sound is already joined to those times. Change caption words unless asked. Remove the source line.
- Add a number, name or fact the people in the video do not say. Draw or paste anything on a real person's face, or make them seem to say or do what they did not.
- Cover the speaker's face, unless an illustration covers the whole frame. No setTimeout, requestAnimationFrame, CSS animation or Math.random. No outside images, no network.
Review your work
{PHOTO_COMMAND} {program} photo <second,second,...>  (up to 24 moments). It joins the photos into see-1.jpg and see-2.jpg for you to open. Look for covered faces, covered words, anything past the frame.
- Final answer: two or three plain {language} sentences, no file names or code."#,
            video.name,
            video.frame().size(),
            video.duration
        ))
    }

    /// The name of the whole look a cut follows.
    pub(super) async fn look_name(&self) -> Result<Option<String>> {
        self.with_studio(|studio, video| {
            let is_look = |template: &&takeworks_library::ChosenTemplate| {
                Look::of_template(template, &studio.templates).is_some()
            };
            Ok(video.templates.iter().rev().find(is_look).map(|template| template.name.clone()))
        })
        .await
    }

    /// Titles and captions over the footage, and what else the user wants there.
    pub(super) async fn draw_cut(&self) -> Result<()> {
        self.draw_cut_page().await?;
        self.keep_version()?;
        let wanted = self.production.read(|video| video.visual_instructions.clone());
        if wanted.is_empty() {
            return Ok(());
        }
        self.production.change(|video| video.session = None);
        let look = self.look_name().await?.map(|name| format!("\n\nThe page already has an animated title, key words that pop, and captions in the look the person chose, #{name}. Keep them. Do only what is still missing; if nothing is missing, change nothing and say so."));
        let task = format!(
            "The page was just made from the new cut. The person also wants on the picture:{}\n{}\n\nDo that in index.html and photograph it again to check. Answer briefly.",
            wishes("", &wanted),
            look.unwrap_or_default()
        );
        let answer = self.work_on_page(task, false).await?;
        self.say(answer);
        Ok(())
    }

    /// A change of a beat montage: slower/faster cuts, drop or swap shots, other voice lines, or visuals.
    pub(super) async fn change_beat(&self, request: &str, wishes: &Map<String, Value>) -> Result<()> {
        let wish = |tool: &str| wishes.get(tool).and_then(Value::as_str).filter(|wish| !wish.is_empty());
        let mut answer = String::new();
        if let Some(recut) = wish("recut") {
            self.production.step("Updating the beat montage");
            answer = self.choose_beat_shots(recut).await?;
            self.production.change(|video| {
                reset(video, &[StepName::Voice, StepName::Visuals, StepName::Check, StepName::Export]);
            });
            if answer.is_empty() {
                "I updated the montage the way you asked.".clone_into(&mut answer);
            }
        }
        let more = wish("edit_visuals");
        if let Some(more) = more {
            self.production.change(|video| video.visual_instructions.push(more.to_owned()));
        }
        if !self.production.read(|video| video.steps.is_done(StepName::Check)) {
            self.production.change(|video| video.answer = Some(answer).filter(|answer| !answer.is_empty()));
            return Ok(());
        }
        if more.is_some() {
            self.keep_version()?;
            let task = format!(
                "The person watched the current montage and says:\n{request}\n\nChange index.html exactly as they want and keep everything unrelated. Photograph the seconds you changed. Only claim what you can see in the photos. Answer briefly."
            );
            let answer = self.work_on_page(task, false).await?;
            self.say(answer);
            self.check_cut().await?;
        } else if !answer.is_empty() {
            self.say(answer);
        }
        Ok(())
    }

    /// A change of a cut: other sentences, more on the picture, or both.
    pub(super) async fn change_cut(&self, request: &str, wishes: &Map<String, Value>) -> Result<()> {
        let wish = |tool: &str| wishes.get(tool).and_then(Value::as_str).filter(|wish| !wish.is_empty());
        let mut answer = String::new();
        if let Some(recut) = wish("recut") {
            self.production.step("Reading your request");
            let old = self.production.read(|video| video.narration.clone());
            answer = self.choose_sentences(recut).await?;
            if !is_same_cut(old.as_ref(), self.production.read(|video| video.narration.clone()).as_ref()) {
                self.production.change(|video| {
                    reset(video, &[StepName::Voice, StepName::Visuals, StepName::Check, StepName::Export]);
                });
            }
            if answer.is_empty() {
                "I cut it again the way you asked.".clone_into(&mut answer);
            }
        }
        let more = wish("edit_visuals");
        if let Some(more) = more {
            self.production.change(|video| video.visual_instructions.push(more.to_owned()));
        }
        if !self.production.read(|video| video.steps.is_done(StepName::Check)) {
            // the answer comes when the new cut is ready, and the agent draws then too
            self.production.change(|video| video.answer = Some(answer).filter(|answer| !answer.is_empty()));
            return Ok(());
        }
        if more.is_some() {
            self.keep_version()?;
            let task = format!(
                "The person watched the current version and says:\n{request}\n\nChange index.html exactly as they want and keep everything unrelated. Photograph the seconds you changed. Only claim what you can see in the photos. Answer briefly."
            );
            let answer = self.work_on_page(task, false).await?;
            self.say(answer);
            self.check_cut().await?;
        } else if !answer.is_empty() {
            self.say(answer);
        }
        Ok(())
    }

    /// Redraws the page of a cut in a whole look.
    pub(super) async fn put_on_look(&self) -> Result<()> {
        self.redraw_in_look().await?;
        self.check_cut().await
    }

    /// Gives the captions of a cut another style.
    pub(super) async fn change_cut_captions(&self) -> Result<()> {
        if !self.change_captions_only().await? {
            self.draw_cut().await?;
        }
        self.check_cut().await
    }

    /// Tells the user about a finished cut: its scenes, and whose video it is.
    pub(super) fn describe_cut(&self) -> String {
        let language = self.production.read(|video| video.talk_language(self.app_language()));
        let answer = self.production.change(|video| video.answer.take()).unwrap_or_default();
        describe(&self.video(), &answer, language.is_english())
    }
}

fn describe(video: &Video, answer: &str, is_english: bool) -> String {
    let mut text = format!("{answer}\n");
    for scene in &video.scenes {
        let _ = write!(text, "\n- **{}** {}", clock(scene.a), scene.name);
    }
    if video.is_beat {
        if let Some(credits) = video.other.get("beat_credits").and_then(Value::as_str).filter(|c| !c.is_empty()) {
            let _ = write!(text, "\n\n{credits}");
        }
        return text.trim().to_owned();
    }
    text += if is_english {
        "\n\nCaptions come from speech recognition. If a word is wrong, click it in Studio to fix it."
    } else {
        "\n\nPhụ đề do máy nghe rồi sửa theo nghĩa. Chữ nào sai thì bấm vào nó trong Studio để gõ lại."
    };
    if let Some(origin) = video.origin.as_ref().filter(|origin| !origin.is_free) {
        let _ = if is_english {
            write!(text, "\n\nThe original belongs to {}. Ask them or credit them before you post it.", origin.channel)
        } else {
            write!(text, "\n\nVideo gốc là của {}. Bạn nên xin phép hoặc ghi nguồn trước khi đăng.", origin.channel)
        };
    }
    text.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use takeworks_video::{Origin, Scene};

    use super::*;

    #[test]
    fn a_finished_cut_is_told_with_its_scenes_and_its_owner() {
        let origin = |is_free| Some(Origin { channel: "Someone".into(), is_free, ..Origin::default() });
        let scene = Scene { name: "Start".into(), a: 65.2, ..Scene::default() };
        let mut video = Video { scenes: vec![scene], origin: origin(false), ..Video::default() };
        let text = describe(&video, "Done.", true);
        assert!(text.starts_with("Done.\n\n- **1:05** Start\n\nCaptions"), "{text}");
        assert!(text.ends_with("The original belongs to Someone. Ask them or credit them before you post it."));
        video.origin = origin(true);
        assert!(!describe(&video, "", false).contains("Someone"));
        assert_eq!((clock(3725.0), clock(0.0)), ("1:02:05".into(), "0:00".into()));
    }
}
