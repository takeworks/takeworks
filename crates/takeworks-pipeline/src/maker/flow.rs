//! The way of a video from one step to the next, and what happens to messages that come in on the way.

use std::{convert::Infallible, sync::Arc, time::Duration};

use serde_json::{Map, Value};
use takeworks_prompts::{StyleQuestion, TemplatePart, remember_style_reading, style_question};
use takeworks_video::{Doubt, Message, Mode, Request, StepName, StepState, Truthy, Video, Waiting, Work};
use tokio::sync::{Mutex, Notify};

use super::{
    Maker, Question, message, reset, script::given_lines, talk, timeline::is_arranged, visuals::wishes, voice,
};
use crate::{Result, error::STOPPED, production::now, text::cut};

/// How often work in progress looks for something new.
const PAUSE: Duration = Duration::from_millis(200);
/// Told to an agent when the voice was recorded again.
const SWAPPED_VOICE: &str = "
This time the person replaces the computer voice with their own. The content is almost the same but the pace differs and some sentences use other words. So:
- Keep the style, drawings, layout and every line that always stays on screen. Do not rebuild. Draw more or change a picture only where a sentence now means something else.
- Move the time of EVERYTHING to the new word times: scenes, movement inside each scene, captions and the sound-effects block. When a scene gets longer, stretch it or add movement with a purpose; nothing stands still for more than 3 seconds.
- Captions copy the new words in narration.json exactly.";

/// Messages the main work takes at once, the oldest first.
struct Taken {
    /// All of them as one.
    message: Message,
    /// When each was sent.
    times: Vec<f64>,
}

/// The steps of this video, in order. The agent's own choice comes first.
pub(super) fn steps(video: &Video) -> Vec<StepName> {
    if video.recorded {
        return StepName::RECORDED.to_vec();
    }
    if !video.chosen_tools.is_empty() {
        return video.chosen_tools.iter().map(|(_, step)| *step).collect();
    }
    if video.by_hand {
        return vec![StepName::Export];
    }
    let is_needed =
        |step: &StepName| video.is_cut || video.is_beat || *step != StepName::Sources || !video.skip_sources;
    StepName::USUAL.into_iter().filter(is_needed).collect()
}

/// Takes the unread messages. Plain ones that piled up are read together, because a later one often corrects an
/// earlier one.
fn take_messages(video: &mut Video) -> Option<Taken> {
    let first = video.messages.iter().position(|message| message.is_unread.0)?;
    video.messages[first].is_unread = Truthy(false);
    let mut message = video.messages[first].clone();
    let mut times = vec![message.at];
    if message.is_only_words() {
        for later in video.messages[first + 1..].iter_mut().filter(|later| later.is_unread.0) {
            if !later.is_only_words() {
                break;
            }
            later.is_unread = Truthy(false);
            message.text += "\n\nThen they wrote, and this counts more than what came before:\n";
            message.text += &later.text;
            times.push(later.at);
        }
    }
    Some(Taken { message, times })
}

/// Whether an agent can deal with messages. A video made by hand needs no narration for that.
pub(super) fn can_read(video: &Video) -> bool {
    is_arranged(video) || video.steps.is_done(StepName::Script)
}

fn has_unread(video: &Video) -> bool {
    video.messages.iter().any(|message| message.is_unread.0)
}

/// Whether something came in that the finished work did not see.
fn has_more(video: &Video) -> bool {
    let must_record = video.must_record_again && video.waiting.is_none();
    can_read(video) && (has_unread(video) || must_record)
}

fn new_times(seconds: f64) -> String {
    format!(
        "The narration changed and the voice was recorded again. Read the new narration.json, move every scene, movement and caption to match, and redraw any scene that no longer fits its sentence. The new total length is {seconds:.3} seconds. Photograph it again to check."
    )
}

impl Maker {
    /// Goes on with the video, unless somebody works on it already.
    pub fn start(&self) {
        let Some(stop) = self.production.claim() else { return };
        let maker = self.clone();
        tokio::spawn(async move { maker.work(stop).await });
    }

    /// Stops everything that is going on, the folder for other editors too.
    pub fn stop(&self) {
        self.production.stop();
        self.production.stop_package.notify_waiters();
    }

    async fn work(&self, stop: Arc<Notify>) {
        let before = self.production.read(talk::last_time);
        loop {
            let done = tokio::select! {
                biased;
                () = stop.notified() => None,
                done = self.advance() => Some(done),
            };
            match done {
                None => self.production.give_up(STOPPED),
                Some(Err(e)) => self.production.failed(&e),
                Some(Ok(())) => {
                    self.production.quiet();
                    if self.production.release_unless(has_more) {
                        if self.production.read(talk::last_time) != before {
                            self.suggest_next().await;
                        }
                        return;
                    }
                    continue;
                }
            }
            self.production.release_unless(|_| false);
            return;
        }
    }

    async fn advance(&self) -> Result<()> {
        // held while a message is dealt with next to the steps
        let side_work = Mutex::new(());
        let steps = async {
            let done = self.run_steps().await;
            let _finished = side_work.lock().await;
            done
        };
        tokio::select! {
            done = steps => done,
            never = self.listen(&side_work) => match never {},
        }
    }

    // ---- the steps

    async fn run_steps(&self) -> Result<()> {
        self.start_over_with_messages();
        let is_new = self.production.read(|video| {
            let has_begun = video.steps.has_begun(StepName::Script) || video.steps.has_begun(StepName::Sources);
            !video.tools_chosen && !video.recorded && video.waiting.is_none() && !has_begun
        });
        if is_new {
            self.production.change(|video| video.failures.clear());
            self.plan_as("Choosing what this video needs").await?;
        }
        loop {
            let is_far_enough = self.production.change(|video| {
                let is_done = video.until.is_some_and(|step| video.steps.is_done(step));
                video.until.take_if(|_| is_done).is_some()
            });
            if is_far_enough {
                return Ok(());
            }
            let (step, taken) = self.production.change(|video| {
                if video.must_record_again && video.waiting.is_none() {
                    record_from_the_start(video);
                }
                let step = steps(video).into_iter().find(|step| !video.steps.is_done(*step));
                let may_read = can_read(video) && step != Some(StepName::Check);
                let taken = may_read.then(|| take_messages(video)).flatten();
                // a step failed and the agent asked instead of trying again: with the answer the work goes on
                if taken.is_some() && video.fill_in_skill.is_none() {
                    video.waiting.take_if(|waiting| *waiting == Waiting::Start);
                }
                (step, taken)
            });
            if let Some(taken) = taken {
                self.read_messages(taken).await?;
                continue;
            }
            let has_to_wait = self.production.read(|video| {
                let is_asked = video.mode == Mode::Auto || video.wants_export;
                video.waiting.is_some() || step == Some(StepName::Export) && !is_asked
            });
            let Some(step) = step.filter(|_| !has_to_wait) else { return Ok(()) };
            if step == StepName::Voice && self.asks_before_it_costs() {
                return Ok(());
            }
            self.run_step(step).await?;
        }
    }

    /// A message sent when there is nothing yet, or an answer to the agent's first question: everything is
    /// decided again.
    fn start_over_with_messages(&self) {
        self.production.change(|video| {
            if video.recorded || can_read(video) || !has_unread(video) {
                return;
            }
            let unread = video.messages.iter_mut().filter(|message| message.is_unread.0);
            let texts = unread.map(|message| {
                message.is_unread = Truthy(false);
                message.text.clone()
            });
            let texts = texts.collect::<Vec<_>>().join("\n");
            // "the first one" means nothing without the question
            let question = video.messages.iter().rev().find(|message| message.from_agent.0);
            if let Some(question) = question.filter(|_| video.waiting == Some(Waiting::Start)) {
                video.idea += &format!("\n\nYou asked: {}", question.text);
            }
            video.idea += &format!("\n\nThey added: {texts}");
            (video.waiting, video.tools_chosen) = (None, false);
            video.chosen_tools.clear();
            reset(video, &[StepName::Sources, StepName::Script]);
        });
    }

    async fn plan_as(&self, line: &str) -> Result<()> {
        self.production.begin(line);
        let planned = self.plan().await;
        self.production.change(|video| video.editing = None);
        planned
    }

    async fn read_messages(&self, Taken { message, times }: Taken) -> Result<()> {
        self.production.change(|video| {
            video.current = None;
            video.was_recorded_again = false;
            video.editing = Some(Work { started: now(), ..Work::default() });
        });
        let answered = self.answer_message(message).await;
        self.production.change(|video| {
            if answered.is_err() {
                // the message stays, so that Retry goes on with it
                for message in video.messages.iter_mut().filter(|message| times.contains(&message.at)) {
                    message.is_unread = Truthy(true);
                }
            } else {
                video.editing = None;
            }
        });
        answered
    }

    /// When another program asked for the video, the owner of the computer agrees before credits are spent.
    fn asks_before_it_costs(&self) -> bool {
        let question = self.production.read(|video| {
            let machine = video.outside.clone().filter(|_| !video.voice_approved && voice::costs_credits(video))?;
            Some(Request {
                kind: "first_voice".into(),
                credit: Some(voice::credits(video)),
                machine: Some(machine),
                ..Request::default()
            })
        });
        let Some(question) = question else { return false };
        self.production.change(|video| video.waiting = Some(Waiting::Voice));
        self.request(question);
        true
    }

    async fn run_step(&self, step: StepName) -> Result<()> {
        if matches!(step, StepName::Voice | StepName::Visuals) {
            self.read_style().await?;
        }
        self.production.change(|video| {
            let state = video.steps.get(step);
            (state.state, state.started, state.ended) = (StepState::Running, Some(now()), None);
            state.jobs.clear();
            video.current = Some(step);
        });
        if step == StepName::Voice && !self.production.read(|video| video.is_cut || video.is_beat) {
            self.cite();
        }
        match self.do_step(step).await {
            Ok(true) => {}
            Ok(false) => {
                self.production.change(|video| {
                    reset(video, &[step]);
                    video.current = None;
                });
                return Ok(());
            }
            Err(e) => {
                if !self.may_plan_again(step, &e) {
                    return Err(e);
                }
                return self.plan_as("Deciding what to do next").await;
            }
        }
        self.finish_step(step).await
    }

    /// Does one step. False: it has to be done again.
    async fn do_step(&self, step: StepName) -> Result<bool> {
        let (is_cut, is_beat, is_recorded) =
            self.production.read(|video| (video.is_cut, video.is_beat, video.recorded));
        match step {
            StepName::Transcribe => self.hear_recording().await?,
            StepName::Sources if is_beat => self.download_footage().await?,
            StepName::Sources if is_cut => self.find_part().await?,
            StepName::Sources => self.find_sources(None).await?,
            StepName::Script if is_beat => self.pick_shots().await?,
            StepName::Script if is_cut => self.pick_sentences().await?,
            StepName::Script if is_recorded => self.read_recording().await?,
            StepName::Script => self.write_script().await?,
            StepName::Voice => {
                return tokio::select! {
                    done = self.record() => done.map(|()| true),
                    () = self.changed_again() => Ok(false),
                };
            }
            StepName::Visuals if is_cut || is_beat => self.draw_cut().await?,
            StepName::Visuals if self.has_page() && self.production.read(|video| video.must_retime) => {
                self.move_to_new_times().await?;
            }
            StepName::Visuals => self.draw().await?,
            StepName::Check => self.check().await?,
            StepName::Export => self.export().await?,
        }
        Ok(true)
    }

    /// Ends when the narration changes.
    async fn changed_again(&self) {
        while !self.production.read(|video| video.must_record_again) {
            tokio::time::sleep(PAUSE).await;
        }
    }

    /// Splits a recording into sentences, and looks up what was said.
    async fn read_recording(&self) -> Result<()> {
        self.split_recording().await?;
        let has_sources = self.production.read(|video| video.voice_swapped && !video.sources.is_empty());
        let checked = async {
            if !has_sources {
                self.find_sources(None).await?;
            }
            self.production.step("Checking what you said against sources");
            self.doubts_about_spoken_words().await
        };
        let doubts = match checked.await {
            Ok(doubts) => doubts,
            // the voice is there, so the video can be made without
            Err(e) if e.is_for_user() => vec![Doubt {
                sentence: "Whole script".into(),
                reason: format!("not checked against sources: {}", cut(&e.to_string(), 120)),
                ..Doubt::default()
            }],
            Err(e) => return Err(e),
        };
        self.production.change(|video| video.doubts = doubts);
        Ok(())
    }

    /// The pictures are there, and only their times have to follow the new voice.
    async fn move_to_new_times(&self) -> Result<()> {
        let is_kept = self.production.change(|video| std::mem::take(&mut video.just_replaced));
        if !is_kept {
            self.keep_version()?;
        }
        let video = self.video();
        let task = format!(
            "{}{}{} Answer briefly: what you changed.",
            new_times(video.duration),
            if video.voice_swapped { SWAPPED_VOICE } else { "" },
            wishes("They also said about the pictures:", &video.instructions)
        );
        let answer = self.work_on_page(task, false).await?;
        self.say(answer);
        Ok(())
    }

    /// What has to be put in order when a step is done.
    async fn finish_step(&self, step: StepName) -> Result<()> {
        match step {
            StepName::Visuals => self.production.change(|video| {
                video.scenes_moved = video.must_retime || video.was_recorded_again;
                (video.must_retime, video.was_recorded_again) = (false, false);
                video.instructions.clear();
            }),
            StepName::Check => {
                if self.production.read(|video| video.is_cut || video.is_beat) {
                    self.production.change(|video| video.version += 1);
                    if self.production.read(|video| video.answer.is_some()) {
                        self.say(self.describe_cut());
                    }
                }
                self.move_locks();
                if self.production.change(|video| std::mem::take(&mut video.scenes_moved)) {
                    self.mention_locks();
                }
            }
            StepName::Export => self.production.change(|video| video.wants_export = false),
            _ => {}
        }
        self.production.end_step(step);
        if step == StepName::Script {
            self.name_video();
        }
        if step == StepName::Export {
            self.forget_export_if_changed();
            self.save_where_asked().await;
        }
        let wants_to_look = self.production.change(|video| {
            let count = video.looks_after.len();
            video.looks_after.retain(|other| *other != step);
            video.looks_after.len() < count
        });
        if wants_to_look { self.plan_as("Deciding what to do next").await } else { Ok(()) }
    }

    /// Another frame of a video keeps the title it got.
    fn name_video(&self) {
        let (name, is_copy) = self.production.read(|video| (video.name.clone(), video.copied_from.is_some()));
        if !is_copy {
            let name = self.desk.productions.unique_title(&name, self.production.id());
            self.production.change(|video| video.name = name);
        }
    }

    async fn save_where_asked(&self) {
        let target = self.production.read(|video| video.save_to.clone()).filter(|target| !target.is_empty());
        let Some(target) = target else { return };
        let saved = self.save_copy(target).await;
        // not before it is there: the app may be closed in the middle
        self.production.change(|video| video.save_to = None);
        if let Err(e) = saved {
            self.say(format!("{e}. The video is still in the app. Use Save a copy to pick another place."));
        }
    }

    /// Finds out what the style means for the voice and the name on the screen. It asks again only when the lines
    /// or the request changed.
    async fn read_style(&self) -> Result<()> {
        let folder = self.desk.videos.root().to_owned();
        let read = match style_question(&self.video(), &folder) {
            StyleQuestion::Done => None,
            StyleQuestion::Known(read) => Some(read),
            StyleQuestion::Ask { key, prompt } => {
                let answer = self.ask_if_possible(Question::short(60), &prompt).await;
                // without an answer the quick guess stays, and the next step asks again
                remember_style_reading(&self.video(), &folder, &key, &answer.into())?
            }
        };
        if let Some(read) = read {
            self.production.change(|video| {
                if let Some(reverb) = read.reverb {
                    video.reverb = reverb.as_f64();
                }
                video.channel = Some(read.channel);
                if let Some(style) = &mut video.style {
                    style.read = Some(read.read);
                }
            });
        }
        Ok(())
    }

    // ---- messages while an agent draws or the voice is recorded

    /// Whether a message can be dealt with right now, next to the steps.
    fn can_listen(&self) -> bool {
        let is_drawing = self.production.inbox().is_some();
        self.production.read(|video| {
            let is_ready = video.steps.is_done(StepName::Script) && video.waiting != Some(Waiting::Script);
            !video.is_cut && !video.is_beat && is_ready && (is_drawing || video.current == Some(StepName::Voice))
        })
    }

    async fn listen(&self, side_work: &Mutex<()>) -> Infallible {
        loop {
            tokio::time::sleep(PAUSE).await;
            let has_work =
                self.can_listen() && self.production.read(|video| has_unread(video) || video.must_record_again);
            if !has_work {
                continue;
            }
            let _busy = side_work.lock().await;
            let goes_on = self.work_beside().await.unwrap_or_else(|e| {
                self.say(format!("I could not do what you just asked: {}", cut(&e.told(), 200)));
                false
            });
            if !goes_on {
                break;
            }
        }
        // the rest is for the main work, which looks at messages before its next step
        std::future::pending().await
    }

    /// One message, or one new recording. False: the main work has to do what is left.
    async fn work_beside(&self) -> Result<bool> {
        // an agent that is about to finish waits for what we have to tell it
        let inbox = self.production.inbox().filter(|inbox| inbox.hold());
        let _released = message::Held(inbox.clone());
        let is_drawing = inbox.is_some();
        let taken = self.production.change(|video| {
            let message = video.messages.iter_mut().find(|message| message.is_unread.0)?;
            message.is_unread = Truthy(false);
            Some(message.clone())
        });
        let mut is_left = false;
        if let Some(message) = taken {
            let Some(beside) = self.sort_beside(&message).await? else {
                // it needs more than the agent at work can do
                self.production.change(|video| mark_unread(video, message.at));
                return Ok(false);
            };
            let message::Beside { changes_words, changes_pictures, chosen } = beside;
            if changes_pictures {
                let request = self.request_of(&message, &[TemplatePart::Look]).await?
                    + &talk::meaning(chosen.as_ref(), "edit_visuals");
                let told = self.production.tell_agent(format!("The person just wrote while you work:\n{request}\n\nDo the part about pictures now, then carry on. Ignore anything about the narration, the app is handling it."));
                is_left = !told
                    && self.production.change(|video| {
                        if video.steps.is_done(StepName::Visuals) {
                            return true;
                        }
                        video.instructions.push(request);
                        false
                    });
            }
            if changes_words {
                let request = self.request_of(&message, &[TemplatePart::Story]).await?
                    + &talk::meaning(chosen.as_ref(), "edit_script");
                let lines = given_lines(&message.text);
                if is_drawing {
                    // a new script while the pictures are being drawn: the drawing stops and starts again with it
                    let before = self.production.read(|video| video.script.clone());
                    if let Some(lines) = &lines {
                        self.use_lines(lines).await?;
                    } else {
                        self.change_script(&request, true).await?;
                    }
                    let changed = self.production.read(|video| video.script != before);
                    if changed {
                        self.production.change(|video| {
                            reset(video, &[StepName::Visuals, StepName::Check, StepName::Export]);
                        });
                        self.stop();
                        let maker = self.clone();
                        tokio::spawn(async move {
                            for _ in 0..200 {
                                tokio::time::sleep(Duration::from_millis(50)).await;
                                if !maker.production.is_running() {
                                    break;
                                }
                            }
                            maker.start();
                        });
                        return Ok(false);
                    }
                } else if let Some(lines) = &lines {
                    self.use_lines(lines).await?;
                } else {
                    self.change_script(&request, is_drawing).await?;
                }
            } else if changes_pictures && !is_drawing && !is_left && !is_answered(chosen.as_ref()) {
                self.say(message::FOR_LATER);
            }
            if is_left {
                self.production.change(|video| mark_unread(video, message.at));
            }
        }
        if is_drawing && self.production.read(|video| video.must_record_again) {
            self.record_beside().await?;
        }
        Ok(!is_left)
    }

    /// Records again while the agent is still drawing, and tells it the new times.
    async fn record_beside(&self) -> Result<()> {
        let script = self.production.read(|video| video.script.clone());
        self.record().await?;
        let duration = self.production.read(|video| video.duration);
        let is_told = self.production.tell_agent(new_times(duration));
        self.production.change(|video| {
            // the user may have changed the words again, and an agent that is gone does not know the times
            video.must_record_again = video.script != script || !is_told;
            video.was_recorded_again |= is_told;
        });
        Ok(())
    }
}

fn is_answered(chosen: Option<&Map<String, Value>>) -> bool {
    chosen.is_some_and(|chosen| chosen.contains_key("answer"))
}

/// The voice says something else now. When there are pictures, only their times will change.
fn record_from_the_start(video: &mut Video) {
    video.must_record_again = false;
    video.must_retime |= video.steps.is_done(StepName::Visuals);
    video.review = None;
    reset(video, &[StepName::Voice, StepName::Visuals, StepName::Check, StepName::Export]);
}

#[expect(clippy::float_cmp, reason = "it is the same number")]
fn mark_unread(video: &mut Video, at: f64) {
    for message in video.messages.iter_mut().filter(|message| message.at == at) {
        message.is_unread = Truthy(true);
    }
}

#[cfg(test)]
mod tests {
    use takeworks_video::{Note, Steps};

    use super::*;

    fn unread(text: &str, at: f64) -> Message {
        Message { text: text.into(), at, is_unread: Truthy(true), from_user: Truthy(true), ..Message::default() }
    }

    #[test]
    fn plain_messages_are_read_together() {
        let noted = Message { notes: vec![Note::default()], ..unread("three", 3.0) };
        let messages = vec![unread("one", 1.0), unread("two", 2.0), noted, unread("four", 4.0)];
        let mut video = Video { messages, ..Video::default() };
        let taken = take_messages(&mut video).unwrap();
        assert_eq!(taken.times, [1.0, 2.0]);
        assert!(taken.message.text.starts_with("one\n\nThen they wrote") && taken.message.text.ends_with("two"));
        assert_eq!(take_messages(&mut video).unwrap().times, [3.0]);
        assert_eq!(take_messages(&mut video).unwrap().times, [4.0]);
        assert!(take_messages(&mut video).is_none());
    }

    #[test]
    fn work_goes_on_while_there_is_something_new() {
        let mut video = Video { steps: Steps::new(StepName::USUAL), ..Video::default() };
        video.messages.push(unread("one", 1.0));
        assert!(!has_more(&video), "without a narration the next start reads it");
        video.steps.get(StepName::Script).state = StepState::Done;
        assert!(has_more(&video));
        video.messages.clear();
        video.must_record_again = true;
        assert!(has_more(&video));
        video.waiting = Some(Waiting::Script);
        assert!(!has_more(&video));
    }

    #[test]
    fn only_times_change_when_there_are_pictures() {
        let mut video = Video { steps: Steps::new(StepName::USUAL), must_record_again: true, ..Video::default() };
        record_from_the_start(&mut video);
        assert!(!video.must_retime && !video.must_record_again);
        video.steps.get(StepName::Visuals).state = StepState::Done;
        record_from_the_start(&mut video);
        assert!(video.must_retime && !video.steps.has_begun(StepName::Visuals));
    }

    #[test]
    fn each_kind_of_video_has_its_steps() {
        let mut video = Video { skip_sources: true, ..Video::default() };
        assert_eq!(steps(&video)[0], StepName::Script);
        video.chosen_tools = vec![("find_sources_tool".into(), StepName::Sources)];
        assert_eq!(steps(&video), [StepName::Sources]);
        video.recorded = true;
        assert_eq!(steps(&video)[0], StepName::Transcribe);
        assert_eq!(steps(&Video { by_hand: true, ..Video::default() }), [StepName::Export]);
    }
}
