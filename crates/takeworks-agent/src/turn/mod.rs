//! Lets an agent do one piece of work and tells what happens meanwhile.
//!
//! Every agent is a program of its own, with its own arguments and its own way to report. The modules
//! here hide that: a [`Task`] goes in, [`Event`]s come out, then the answer. Dropping the future stops
//! the agent and everything it started.

mod agy;
mod api;
mod claude;
mod codex;
mod devin;
mod event;
mod headless;
mod inbox;
mod start;

use std::{io, path::PathBuf, time::Duration};

use serde_json::Value;
use takeworks_programs::last_words;
use takeworks_settings::AgentId;

pub use devin::ask_devin;
pub use event::{Activity, Event, Usage};
pub use inbox::Inbox;
use start::Start;

/// How often `agy` is told to go on after it tried something it may not do.
const REMINDERS: usize = 3;

/// What an agent is asked to do, and what it may do for it.
#[derive(Debug, Clone)]
pub struct Task {
    /// Which agent.
    pub agent: AgentId,
    /// The model it uses.
    pub model: String,
    /// How long it thinks. Empty: as it likes.
    pub effort: String,
    /// The folder it works in. None: it only answers.
    pub folder: Option<PathBuf>,
    /// Whether it may change files in that folder.
    pub may_edit: bool,
    /// Whether it may search the web.
    pub may_search: bool,
    /// Folders with programs, separated the way the system does it.
    pub search_path: String,
    /// Variables it gets besides the usual ones.
    pub environment: Vec<(String, String)>,
    /// How it starts the app's program. Empty: not at all.
    pub program: String,
    /// The longest one turn may take.
    pub patience: Duration,
    /// Where its reports are kept.
    pub logs: Option<PathBuf>,
    /// What the session cost before, in US dollars.
    pub spent: f64,
    /// For a model behind an API key.
    pub price: Price,
}

/// What a model behind an API key costs, in US dollars.
#[derive(Debug, Clone, Copy, Default)]
pub struct Price {
    /// The most that may be spent.
    pub limit: f64,
    /// What was spent before.
    pub used: f64,
    /// For one token it reads.
    pub input: f64,
    /// For one token it writes.
    pub output: f64,
}

/// What the agent said at the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// Its words.
    pub text: String,
    /// Goes on with this conversation another time.
    pub session: Option<String>,
}

/// Why there is no answer.
#[derive(Debug, thiserror::Error)]
pub enum TurnError {
    /// The agent could not be started, or its folder not be used.
    #[error("{0}")]
    Io(#[from] io::Error),
    /// It took longer than it may.
    #[error("stopped after {0} minutes")]
    TooSlow(u64),
    /// The money for this video is used up.
    #[error("This video has used ${used:.2}, close to your ${limit} limit. Raise the limit in Settings, then retry")]
    BudgetReached {
        /// What was spent, in US dollars.
        used: f64,
        /// The most that may be spent.
        limit: f64,
    },
    /// The model behind an API key said why, or nothing at all.
    #[error("{0}")]
    Model(String),
    /// It reported a problem.
    #[error("{agent} error: {reason}")]
    Failed {
        /// Its name.
        agent: &'static str,
        /// The last thing it said about it.
        reason: String,
    },
}

/// How a single run went wrong, as its reader sees it.
#[derive(Debug, PartialEq, Eq)]
enum Failure {
    /// It tried something it may not do, and gave up.
    Denied,
    BudgetReached,
    Said(String),
}

/// Understands what one agent prints.
trait Reader: Send {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>);
    fn session(&self) -> Option<&str>;
    fn answer(&self) -> Result<String, Failure>;
}

/// Lets the agent work until it answers and no message is left in `inbox`.
pub async fn run(
    task: &Task,
    prompt: &str,
    session: Option<String>,
    inbox: &Inbox,
    tell: &mut (dyn FnMut(Event) + Send),
) -> Result<Answer, TurnError> {
    let result = work(task, prompt, session, inbox, tell).await;
    inbox.close();
    result
}

async fn work(
    task: &Task,
    prompt: &str,
    mut session: Option<String>,
    inbox: &Inbox,
    tell: &mut (dyn FnMut(Event) + Send),
) -> Result<Answer, TurnError> {
    let mut prompt = match (task.agent, task.may_search) {
        (AgentId::Agy, true) => format!("{}{prompt}", agy::SEARCH),
        _ => prompt.to_owned(),
    };
    let (mut reminders, mut spent) = (0, 0.0);
    loop {
        let used = spent;
        let mut count = |event: Event| {
            if let Event::Used(usage) = &event {
                spent += usage.dollars;
            }
            tell(event);
        };
        let is_new = session.is_none();
        if is_new && task.folder.is_some() {
            session = match task.agent {
                AgentId::Claude => Some(uuid::Uuid::new_v4().to_string()),
                AgentId::Api | AgentId::Byok => Some(format!("tw-{}", uuid::Uuid::new_v4().simple())),
                _ => None,
            };
        }
        let has_page = task.folder.as_ref().is_some_and(|folder| folder.join("index.html").exists());
        let mut reader: Box<dyn Reader> = match task.agent {
            AgentId::Claude => Box::new(claude::Claude::new(has_page, if is_new { 0.0 } else { task.spent })),
            AgentId::Codex => Box::new(codex::Codex::new(has_page)),
            AgentId::Grok | AgentId::Cursor => Box::<headless::Headless>::default(),
            AgentId::Agy => Box::new(agy::Agy::new(has_page)),
            AgentId::Api | AgentId::Byok => Box::new(api::Api::new(has_page)),
        };
        let start = Start::new(task, session.as_deref(), is_new, &prompt, used).await?;
        let ended = start.run(task, reader.as_mut(), inbox, &mut count).await?;
        session = reader.session().map(str::to_owned).or(session);
        prompt = match reader.answer() {
            Ok(text) if ended.is_success => {
                // Claude reads messages while it works, so nothing is left to say
                let more = if task.agent == AgentId::Claude { Vec::new() } else { inbox.next().await };
                if more.is_empty() {
                    return Ok(Answer { text, session });
                }
                tell(Event::Answered(text));
                more.join("\n\n")
            }
            Err(Failure::BudgetReached) => {
                let used = task.price.used + spent;
                return Err(TurnError::BudgetReached { used, limit: task.price.limit });
            }
            Err(Failure::Denied) if ended.is_success && session.is_some() && reminders < REMINDERS => {
                reminders += 1;
                agy::GO_ON.to_owned()
            }
            other => {
                let said = if let Err(Failure::Said(said)) = other { said } else { String::new() };
                if task.agent.is_api() {
                    let silent = "The model did not answer. Retry";
                    return Err(TurnError::Model(if said.is_empty() { silent.to_owned() } else { said }));
                }
                let reason = last_words(if said.is_empty() { &ended.printed } else { &said });
                return Err(TurnError::Failed { agent: task.agent.name(), reason });
            }
        };
    }
}

#[cfg(test)]
mod tests;
