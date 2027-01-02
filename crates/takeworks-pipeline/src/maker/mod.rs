//! Makes one video, from the idea to the file, and does what the user asks for on the way.

mod agent_timeline;
mod arrange;
mod beat;
mod by_hand;
mod caption_place;
mod captions;
mod check;
mod choose;
mod clear_voice;
mod commands;
mod compare;
mod copies;
mod create;
mod cut;
mod cut_page;
mod errands;
mod export;
mod fill_in;
mod find_part;
mod flow;
mod footage;
mod globe;
mod hand_export;
mod join;
mod kits;
mod lesson;
mod lettering;
mod message;
mod package;
mod plan;
mod recording;
mod redact;
mod rewind;
mod scenes;
mod script;
mod skill;
mod small_pictures;
mod sources;
mod sped;
mod spill;
mod swap;
mod talk;
#[cfg(all(test, unix))]
mod tests;
mod timeline;
mod tools;
mod verify;
mod view;
mod visuals;
mod voice;
mod words;

use std::{fs, path::PathBuf, sync::Arc, time::Duration};

use serde::Serialize;
use serde_json::{Map, Value};
use takeworks_agent::{
    helper_command,
    turn::{Answer, Event, Inbox, ask_devin},
};
use takeworks_library::{Library, VideoRef};
use takeworks_prompts::Studio;
use takeworks_settings::AgentId;
use takeworks_sources::Steps;
use takeworks_video::{Language, Message, StepName, Video};

pub use by_hand::ByHand;
pub use create::{NewVideo, RECORDINGS, idea_of_recording};
pub use fill_in::FillIn;
pub use visuals::Drawing;

use crate::{Desk, Error, Production, Result, answer, crew::Turn, production::words, work::busy};

/// Asks for a plain JSON answer.
const ONLY_JSON: &str = "Answer in plain text and use no tools. Return only JSON.\n\n";

/// One video and everything needed to make it. Clones are the same video.
#[derive(Debug, Clone)]
pub struct Maker {
    desk: Arc<Desk>,
    production: Arc<Production>,
}

/// How an agent is asked something without a page to work on.
#[derive(Debug, Clone, Copy)]
struct Question {
    effort: &'static str,
    seconds: u64,
    may_search: bool,
}

impl Question {
    const fn short(seconds: u64) -> Self {
        Self { effort: "low", seconds, may_search: false }
    }
}

impl Desk {
    /// Works on one of the videos.
    pub fn maker(self: &Arc<Self>, production: Arc<Production>) -> Maker {
        Maker { desk: self.clone(), production }
    }
}

impl Maker {
    /// The video.
    pub fn production(&self) -> &Arc<Production> {
        &self.production
    }

    fn video(&self) -> Video {
        self.production.video()
    }

    fn app_language(&self) -> Language {
        self.desk.crew.language()
    }

    fn agent(&self) -> Result<AgentId> {
        self.desk.crew.agent()
    }

    fn logs(&self) -> PathBuf {
        self.production.folder().join("logs")
    }

    /// The command that starts the app's program for photos and tools.
    fn helper(&self, agent: AgentId) -> String {
        helper_command(agent.id(), &self.desk.crew.helper)
    }

    /// Runs `work` with everything the prompts need, where reading files is fine.
    async fn with_studio<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Studio, &Video) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (desk, video) = (self.desk.clone(), self.video());
        let photo_program = format!("{} photo", self.helper(self.agent()?)).into();
        let language = self.app_language();
        busy(move |_| {
            let templates = desk.library.templates()?;
            let studio = Studio { library: &desk.library, templates, videos: &desk.videos, language, photo_program };
            work(&studio, &video)
        })
        .await
    }

    /// Reads or changes the library.
    async fn with_library<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Library) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let library = self.desk.library.clone();
        busy(move |_| work(&library)).await
    }

    /// Shows the steps of work in another crate.
    fn shown_steps(&self) -> Steps {
        let production = self.production.clone();
        Steps::new(move |line| production.step(&line))
    }

    /// The app says something to the user.
    fn say(&self, text: impl Into<String>) {
        self.say_message(words(text));
    }

    fn say_message(&self, message: Message) {
        let agent = self.agent().unwrap_or(AgentId::Claude);
        self.production.say(message, agent.id(), self.app_language());
    }

    /// Writes down what an agent answered, to look for mistakes later.
    fn log(&self, name: &str, answer: &str) {
        let folder = self.logs();
        let _ = fs::create_dir_all(&folder).and_then(|()| fs::write(folder.join(format!("{name}.txt")), answer));
    }

    /// One turn, with what it used counted for the video.
    async fn turn(
        &self,
        turn: Turn,
        prompt: &str,
        session: Option<String>,
        inbox: &Inbox,
        show: &mut (dyn FnMut(Event) + Send),
    ) -> Result<Answer> {
        let (agent, draws) = (turn.agent, turn.may_edit);
        let is_counted = agent == AgentId::Claude && (draws || turn.is_large);
        let turn = Turn { used: self.production.read(|video| video.cost), logs: self.logs().into(), ..turn };
        let mut hear = |event: Event| {
            if let Event::Used(usage) = event {
                self.production.change(|video| {
                    video.tokens += usage.tokens;
                    if agent.is_api() {
                        video.cost = rounded(video.cost + usage.dollars, 6);
                    } else if draws {
                        video.session_price += usage.dollars;
                    }
                    if is_counted {
                        video.price = rounded(video.price + usage.dollars, 3);
                    }
                });
            }
            show(event);
        };
        self.desk.crew.turn(turn, prompt, session, inbox, &mut hear).await
    }

    /// Asks something. The answer is text.
    async fn ask(&self, question: Question, prompt: &str) -> Result<String> {
        let agent = self.agent()?;
        // Claude decides by itself how long it thinks, except for a search
        let effort = if question.may_search || agent != AgentId::Claude { question.effort } else { "" };
        let turn = Turn {
            effort: effort.to_owned(),
            may_search: question.may_search,
            patience: Duration::from_secs(question.seconds),
            ..Turn::new(agent)
        };
        Ok(self.turn(turn, prompt, None, &Inbox::default(), &mut |_| ()).await?.text)
    }

    /// Asks something that is answered with an object. `None`: it answered something else.
    async fn ask_object(&self, question: Question, prompt: &str) -> Result<Option<Map<String, Value>>> {
        Ok(answer::object(&self.ask(question, &format!("{ONLY_JSON}{prompt}")).await?))
    }

    /// The same for something that can be done without: a failure is an empty answer.
    async fn ask_if_possible(&self, question: Question, prompt: &str) -> Map<String, Value> {
        match self.ask_object(question, prompt).await {
            Ok(found) => found.unwrap_or_default(),
            Err(e) => {
                takeworks_video::diagnostic!("{}: an agent did not answer: {e}", self.production.id());
                Map::new()
            }
        }
    }

    /// Lets the program of Devin look something over, because its answers are free. Without it the user's agent
    /// does. Three tries.
    async fn review(&self, log: &str, prompt: &str) -> Result<Map<String, Value>> {
        self.review_with("low", log, prompt).await
    }

    async fn review_with(&self, effort: &'static str, log: &str, prompt: &str) -> Result<Map<String, Value>> {
        let prompt = format!("{ONLY_JSON}{prompt}");
        let mut said = String::new();
        for _ in 0..3 {
            let free = if self.agent()?.is_api() {
                None
            } else {
                ask_devin(&prompt, effort, &self.desk.crew.search_path).await?
            };
            said = match free {
                Some(answer) => answer,
                None => self.ask(Question { effort, ..Question::short(300) }, &prompt).await?,
            };
            self.log(log, &said);
            if let Some(found) = answer::object(&said) {
                return Ok(found);
            }
        }
        let words = said.split_whitespace().filter(|word| !word.contains("://")).collect::<Vec<_>>().join(" ");
        let skipped = words.chars().count().saturating_sub(160);
        Err(Error::NoCheck(words.chars().skip(skipped).collect()))
    }

    /// Whether the page was drawn before.
    fn has_page(&self) -> bool {
        self.production.web().join("index.html").is_file()
    }
}

fn rounded(number: f64, digits: i32) -> f64 {
    let unit = 10_f64.powi(digits);
    (number * unit).round() / unit
}

/// Who may see which files of the library.
fn place(video: &Video) -> VideoRef<'_> {
    VideoRef { id: &video.id, project: video.project.as_deref() }
}

/// JSON with every field on its own line, as the video's other files have it.
fn write_json(file: &std::path::Path, value: &impl Serialize) -> Result<()> {
    let value = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    // never half a file, also when the app is killed or two write at once
    let mut new = tempfile::NamedTempFile::new_in(file.parent().unwrap_or(std::path::Path::new(".")))?;
    std::io::Write::write_all(&mut new, &value)?;
    #[cfg(unix)]
    fs::set_permissions(new.path(), std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
    new.persist(file).map_err(|e| e.error)?;
    Ok(())
}

/// These steps have to be done again.
fn reset(video: &mut Video, steps: &[StepName]) {
    video.steps.reset(steps.iter().copied());
}

/// The words of a list, each on its own line.
fn lines<T: AsRef<str>>(list: impl IntoIterator<Item = T>) -> String {
    list.into_iter().map(|line| format!("\n- {}", line.as_ref())).collect()
}
