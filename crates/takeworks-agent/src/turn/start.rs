//! One run of an agent's program.

use std::{
    io::{self, Write as _},
    path::Path,
    process::Stdio,
};

use serde_json::Value;
use takeworks_programs::{Group, last_words};
use takeworks_settings::AgentId;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    time::{Instant, timeout_at},
};

use super::{Event, Inbox, Reader, Task, TurnError, agy, api, claude, codex};
use crate::process::find;

/// A command on Windows holds 32,767 characters, and `agy` takes its request only there.
const LONG_PROMPT: usize = 12_000;
const READ_THE_FILE: &str = "Read the whole file request.md in this folder with your file reading tool, in several parts if it is long. It is the request from the app. Do exactly what it says and answer the way it asks.";

/// How a run ended.
#[derive(Debug)]
pub(super) struct Ended {
    pub is_success: bool,
    /// The last words it printed.
    pub printed: String,
}

/// A program that was started.
pub(super) struct Start {
    child: Child,
    group: Group,
    input: Option<ChildStdin>,
    /// The working folder of an agent that only answers. It goes away with the run.
    _empty: tempfile::TempDir,
}

impl Start {
    /// Starts the agent and gives it the prompt. `spent`: what this turn cost so far.
    pub async fn new(
        task: &Task,
        session: Option<&str>,
        is_new: bool,
        prompt: &str,
        spent: f64,
    ) -> Result<Self, TurnError> {
        let empty = tempfile::tempdir()?;
        let folder = task.folder.as_deref().unwrap_or(empty.path());
        let (arguments, request) = match task.agent {
            AgentId::Claude => {
                (claude::arguments(task, session.unwrap_or_default(), is_new), Some(claude::message(prompt)))
            }
            AgentId::Codex => (codex::arguments(task, session), Some(prompt.to_owned())),
            AgentId::Grok | AgentId::Cursor => (super::headless::arguments(task, session), Some(prompt.to_owned())),
            AgentId::Agy => {
                let is_long = cfg!(windows) && prompt.chars().count() > LONG_PROMPT;
                if is_long {
                    std::fs::write(folder.join("request.md"), prompt)?;
                }
                (agy::arguments(task, session, if is_long { READ_THE_FILE } else { prompt }), None)
            }
            AgentId::Api | AgentId::Byok => {
                (vec!["--agent-api".to_owned()], Some(api::job(task, session, prompt, spent).to_string()))
            }
        };
        let mut child = command(task, folder)?
            .args(arguments)
            .stdin(if request.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let group = Group::new(child.id());
        let mut input = child.stdin.take();
        if let (Some(pipe), Some(request)) = (&mut input, request) {
            // an agent that ends right away says why in what it prints
            let _ = pipe.write_all(request.as_bytes()).await;
            let _ = pipe.flush().await;
        }
        // only Claude reads messages while it works
        let input = input.filter(|_| task.agent == AgentId::Claude);
        Ok(Self { child, group, input, _empty: empty })
    }

    /// Follows it until it ends.
    pub async fn run(
        mut self,
        task: &Task,
        reader: &mut dyn Reader,
        inbox: &Inbox,
        tell: &mut (dyn FnMut(Event) + Send),
    ) -> Result<Ended, TurnError> {
        let deadline = Instant::now() + task.patience;
        // the group ends with `self` when this is late or dropped
        timeout_at(deadline, self.follow(task, reader, inbox, tell))
            .await
            .map_err(|_| TurnError::TooSlow(task.patience.as_secs() / 60))?
            .inspect(|_| self.group.ended())
            .map_err(TurnError::Io)
    }

    async fn follow(
        &mut self,
        task: &Task,
        reader: &mut dyn Reader,
        inbox: &Inbox,
        tell: &mut (dyn FnMut(Event) + Send),
    ) -> io::Result<Ended> {
        let missing = || io::Error::other("its output could not be read");
        let mut output = BufReader::new(self.child.stdout.take().ok_or_else(missing)?);
        let mut errors = self.child.stderr.take().ok_or_else(missing)?;
        // read at the same time, so that a full pipe never blocks the agent
        let errors = tokio::spawn(async move {
            let mut all = Vec::new();
            let _ = errors.read_to_end(&mut all).await;
            String::from_utf8_lossy(&all).into_owned()
        });
        let mut log = Log::open(task)?;
        let (mut line, mut events, mut printed) = (Vec::new(), Vec::new(), String::new());
        let mut earlier = None;
        loop {
            let more = tokio::select! {
                // a line that is cut off here is read further the next time
                read = output.read_until(b'\n', &mut line) => {
                    if read? == 0 { break }
                    None
                }
                more = inbox.message(), if self.input.is_some() => Some(more),
            };
            if let Some(more) = more {
                self.pass_on(more).await;
                continue;
            }
            let text = String::from_utf8_lossy(&line).into_owned();
            line.clear();
            let Ok(report) = serde_json::from_str::<Value>(&text) else {
                printed.push_str(&text);
                printed = last_words(&printed);
                continue;
            };
            log.add(&text, &report)?;
            reader.read(&report, &mut events);
            events.drain(..).for_each(&mut *tell);
            if task.agent == AgentId::Claude && report["type"] == "result" {
                // it answers again after a message, so the answer before it has to be told
                earlier.take().into_iter().for_each(|text| tell(Event::Answered(text)));
                earlier = reader.answer().ok();
                let more = if earlier.is_some() { inbox.next().await } else { Vec::new() };
                if more.is_empty() {
                    // it ends once nothing more can come
                    self.input = None;
                }
                self.pass_on(more).await;
            }
        }
        self.input = None;
        let status = self.child.wait().await?;
        let errors = errors.await.unwrap_or_default();
        log.add_errors(&errors)?;
        Ok(Ended { is_success: status.success(), printed: last_words(&format!("{printed}\n{errors}")) })
    }

    async fn pass_on(&mut self, messages: Vec<String>) {
        let Some(input) = &mut self.input else { return };
        for message in messages {
            let _ = input.write_all(claude::message(&message).as_bytes()).await;
        }
        let _ = input.flush().await;
    }
}

/// The agent's program, with none of the user's keys in its environment.
fn command(task: &Task, folder: &Path) -> io::Result<Command> {
    let program = match task.agent {
        AgentId::Api | AgentId::Byok => std::env::current_exe()?,
        agent => find(agent.program(), &task.search_path).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("{} CLI not found. Check {} in PATH", agent.name(), agent.program()),
            )
        })?,
    };
    let mut command = Command::from(takeworks_programs::command(program));
    command.current_dir(folder).env("PATH", &task.search_path).envs(task.environment.iter().cloned());
    if let (AgentId::Codex, Some(home)) = (task.agent, std::env::var_os("CODEX_HOME")) {
        command.env("CODEX_HOME", home);
    }
    command.kill_on_drop(true);
    Ok(command)
}

/// Letters kept of what an agent writes next to its report.
const MOST_ERRORS: usize = 4000;

/// Keeps what an agent reports, without the pieces of text that come again as a whole.
struct Log(Option<std::fs::File>);

impl Log {
    fn open(task: &Task) -> io::Result<Self> {
        let folder = task.logs.as_ref().filter(|_| task.folder.is_some() || task.agent.is_api());
        let Some(folder) = folder else { return Ok(Self(None)) };
        std::fs::create_dir_all(folder)?;
        let file = folder.join(format!("{}.jsonl", task.agent.id()));
        std::fs::OpenOptions::new().create(true).append(true).open(file).map(Some).map(Self)
    }

    fn add(&mut self, line: &str, report: &Value) -> io::Result<()> {
        let is_piece = report["type"] == "stream_event" || report["t"] == "text";
        match &mut self.0 {
            Some(file) if !is_piece => file.write_all(line.as_bytes()),
            _ => Ok(()),
        }
    }

    /// The end of what it wrote next to its report: Codex says only there which commands were blocked.
    fn add_errors(&mut self, errors: &str) -> io::Result<()> {
        let errors = errors.trim();
        let start = errors.char_indices().rev().nth(MOST_ERRORS - 1).map_or(0, |(at, _)| at);
        match &mut self.0 {
            Some(file) if !errors.is_empty() => {
                writeln!(file, "{}", serde_json::json!({"type": "stderr", "text": &errors[start..]}))
            }
            _ => Ok(()),
        }
    }
}
