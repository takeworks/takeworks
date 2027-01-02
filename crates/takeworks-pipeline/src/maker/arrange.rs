//! An agent that edits a video made by hand, on the same timeline as the user.

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use takeworks_agent::{
    Shell,
    turn::{Event, Inbox},
};
use takeworks_media::{Size, contact_sheet};
use takeworks_prompts::{self as prompts, TemplatePart};
use takeworks_settings::AgentId;
use takeworks_timeline::{Copy, FPS, Kind, Track};
use takeworks_video::Message;

use super::{
    Maker,
    hand_export::shots,
    visuals::{Open, tool_rules, usual_effort, windows_note},
};
use crate::{Result, crew::Turn, work::busy};

/// The longest an agent may work on one message.
const PATIENCE: Duration = Duration::from_secs(1200);
/// The most films it gets an overview of.
const MOST_SHEETS: usize = 12;

impl Maker {
    /// Deals with one message about a video made by hand. What changes is one step to undo.
    pub(super) async fn answer_by_hand(&self, message: &Message) -> Result<()> {
        self.production.step("Reading your request");
        let agent = self.agent()?;
        let web = self.production.web();
        fs::create_dir_all(&web)?;
        self.choose_session(agent, &web).await?;
        self.begin_agent_step();
        self.tell_timeline().await?;
        self.draw_overviews().await?;

        let program = self.helper(agent);
        let request = self.request_of(message, &[TemplatePart::Look]).await?;
        let session = self.production.read(|video| video.session.clone());
        let is_new = session.is_none();
        let own = program.clone();
        let mut prompt =
            self.with_studio(move |studio, video| Ok(prompts::arrange(studio, video, &request, &own, is_new))).await?;
        prompt += &self.describe_tools(&web, Shell::of(agent.id())).await?;
        if agent != AgentId::Claude && is_new {
            prompt += &tool_rules(agent, &program);
            prompt += &windows_note(Shell::of(agent.id()), &program);
        }
        prompt = self.with_new_names(prompt);

        let inbox = Arc::new(Inbox::default());
        let _open = Open(self);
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
        self.production.change(|video| (video.session, video.renamed) = (answer.session, false));
        self.say(answer.text);
        Ok(())
    }

    /// Pictures with moments of each film, so that the agent sees what is in it. Made once.
    async fn draw_overviews(&self) -> Result<()> {
        let (maker, web) = (self.clone(), self.production.web());
        busy(move |stop| {
            let media = maker.production.read(|video| {
                let timeline = video.timeline.known()?;
                let films = timeline.media.iter().filter(|m| m.kind == Kind::Video && m.copy == Copy::Ready);
                Some(films.cloned().collect::<Vec<_>>())
            });
            let files = maker.desk.library.footage()?;
            let missing = |clip: &str| Some(web.join(overview(clip))).filter(|file| !file.exists());
            for media in media.unwrap_or_default().iter().take(MOST_SHEETS) {
                let (Some(target), Some(file)) =
                    (missing(&media.clip), files.iter().find(|file| file.id == media.footage))
                else {
                    continue;
                };
                let copy = web.join("clips").join(format!("{}.mp4", media.clip));
                contact_sheet(file, &copy, (0.0, None), &target, stop)?;
            }
            Ok(())
        })
        .await
    }

    /// Render an isolated JPEG without overwriting the agent's contact sheets.
    pub async fn studio_frame(&self, at: u32) -> Result<Vec<u8>> {
        let _turn = self.production.command.lock().await;
        if self.production.is_running() {
            return Err(crate::Error::Refused("Wait for the current job to finish"));
        }
        let timeline = self.current_timeline().ok_or_else(|| crate::Error::Refused(self.no_timeline_reason()))?;
        if at >= timeline.frames() {
            return Err(crate::Error::Refused("Frame outside the timeline"));
        }
        if timeline.media.iter().any(|media| media.is_scene()) {
            self.prepare_page_film().await?;
        }
        let folder = tempfile::tempdir()?;
        let photos = self.render_photos(&[f64::from(at) / f64::from(FPS)], folder.path().to_owned(), timeline).await?;
        let file = photos.first().ok_or(crate::Error::Refused("No ready clip at that frame"))?;
        Ok(fs::read(file)?)
    }

    /// Pictures of what the timeline shows at these seconds.
    pub(super) async fn photograph_timeline(&self, moments: &[f64]) -> Result<Vec<PathBuf>> {
        let Some(timeline) = self.current_timeline() else { return Ok(Vec::new()) };
        self.render_photos(moments, self.production.folder().join("shots/timeline"), timeline).await
    }

    async fn render_photos(
        &self,
        moments: &[f64],
        target: PathBuf,
        timeline: takeworks_timeline::Timeline,
    ) -> Result<Vec<PathBuf>> {
        let (maker, moments) = (self.clone(), moments.to_vec());
        busy(move |stop| {
            let folder = maker.production.folder();
            let video = maker.video();
            let timeline = &timeline;
            let placed = timeline.placed();
            let frame = video.frame();
            let size = Size { width: frame.width, height: frame.height };

            fs::create_dir_all(&target)?;
            let mut photos = Vec::new();
            for (i, moment) in moments.into_iter().enumerate() {
                let at = picture_at(moment);
                let main =
                    placed.iter().filter(|part| part.item.track == Track::Main && part.media.copy == Copy::Ready);
                if !main.into_iter().any(|part| part.start <= at && at < part.end()) {
                    continue;
                }
                let mut start = 0;
                let shot = shots(&folder, timeline).into_iter().find_map(|shot| {
                    start += shot.length;
                    (at < start).then(|| shot.piece((at + shot.length - start).into(), 1))
                });
                let Some(shot) = shot else { continue };
                let photo = target.join(format!("{i:02}.jpg"));
                let layers = maker.layers_on(timeline, frame, Some(at))?;
                shot.draw_first(size, (&layers, at), &photo, stop)?;
                photos.push(photo);
            }
            Ok(photos)
        })
        .await
    }
}

/// Where the overview of a film lies, next to the page.
pub(super) fn overview(clip: &str) -> String {
    format!("clips/{clip}-look.jpg")
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a video is a few hours long at most")]
fn picture_at(second: f64) -> u32 {
    (second.max(0.0) * f64::from(FPS) + 0.001) as u32
}
