//! OpenAI Codex.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::{
    Failure, Reader, Task,
    event::{Activity, Event, Progress, Usage, is_photo, is_tool, pattern},
};

/// A command that writes the page.
static WRITES: LazyLock<Regex> = LazyLock::new(|| pattern(r"write_text|<<|sed -i|> *index"));

/// How to start it. The prompt goes to its input. The user's own configuration stays out, and so does the network.
pub(super) fn arguments(task: &Task, session: Option<&str>) -> Vec<String> {
    let mut all: Vec<&str> = Vec::new();
    if task.may_search {
        all.push("--search");
    }
    all.push("exec");
    if session.is_some() {
        all.push("resume");
    }
    all.extend(["--json", "--skip-git-repo-check", "--ignore-user-config"]);
    all.extend(["hooks", "apps", "plugins", "multi_agent"].iter().flat_map(|part| ["--disable", part]));
    all.extend(["-m", &task.model]);
    if task.folder.is_none() {
        all.push("--ephemeral");
    }
    let effort = format!("model_reasoning_effort=\"{}\"", task.effort);
    let sandbox = format!("sandbox_mode=\"{}\"", if task.may_edit { "workspace-write" } else { "read-only" });
    all.extend(["-c", &effort, "-c", &sandbox, "-c", "approval_policy=\"never\""]);
    all.extend(windows_sandbox(task.may_edit, cfg!(windows)));
    all.extend(session);
    all.push("-");
    all.into_iter().map(str::to_owned).collect()
}

/// On Windows Codex may only read, whatever `sandbox_mode` says, until one of its sandboxes is chosen. The user's
/// choice stays out with their configuration. This is the one that needs no administrator.
fn windows_sandbox(may_edit: bool, is_windows: bool) -> &'static [&'static str] {
    if may_edit && is_windows { &["-c", "windows.sandbox=\"unelevated\""] } else { &[] }
}

/// Reads what it prints.
#[derive(Debug, Default)]
pub(super) struct Codex {
    progress: Progress,
    session: Option<String>,
    last: String,
    is_done: bool,
    error: String,
}

impl Codex {
    pub fn new(has_page: bool) -> Self {
        Self { progress: Progress::new(has_page), ..Self::default() }
    }

    fn works(&mut self, item: &Value, is_done: bool, events: &mut Vec<Event>) {
        let kind = item["type"].as_str().unwrap_or_default();
        let command = item["command"].as_str().unwrap_or_default();
        let is_command = kind == "command_execution";
        if kind == "file_change" || is_command && command.contains("index.html") && WRITES.is_match(command) {
            self.progress.draws(is_done, events);
        } else if is_photo(command) {
            self.progress.does(Activity::TakesPhotos, events);
        } else if command.contains("style-") {
            self.progress.does(Activity::ReadsStyle, events);
        } else if command.contains("narration.json") {
            self.progress.does(Activity::ReadsTiming, events);
        } else if kind.contains("image") {
            self.progress.does(Activity::LooksAtPhotos, events);
        } else if is_command && !is_tool(command) {
            self.progress.does(Activity::ReadsPage, events);
        }
    }
}

impl Reader for Codex {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>) {
        let item = &line["item"];
        let kind = line["type"].as_str().unwrap_or_default();
        match kind {
            "thread.started" => self.session = line["thread_id"].as_str().map(str::to_owned),
            "item.completed" if item["type"] == "agent_message" => {
                self.last = item["text"].as_str().unwrap_or_default().to_owned();
                events.extend([Event::Speaks, Event::Words(self.last.clone()), Event::Spoke]);
            }
            "item.started" => self.works(item, false, events),
            _ if item["type"] == "file_change" => self.works(item, kind == "item.completed", events),
            "turn.completed" => {
                self.is_done = true;
                let count = |name: &str| line["usage"][name].as_u64().unwrap_or_default();
                let tokens =
                    count("input_tokens").saturating_sub(count("cached_input_tokens")) + count("output_tokens");
                events.push(Event::Used(Usage { tokens, dollars: 0.0 }));
            }
            "error" | "turn.failed" => {
                let message = line["message"].as_str().or(line["error"]["message"].as_str());
                self.error = message.map_or_else(|| line.to_string(), str::to_owned);
            }
            _ => {}
        }
    }

    fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    fn answer(&self) -> Result<String, Failure> {
        let answer = self.last.trim();
        if self.is_done && !answer.is_empty() { Ok(answer.to_owned()) } else { Err(Failure::Said(self.error.clone())) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_can_write_the_page_on_windows() {
        assert_eq!(windows_sandbox(true, true), ["-c", "windows.sandbox=\"unelevated\""]);
        assert!(windows_sandbox(false, true).is_empty() && windows_sandbox(true, false).is_empty());
    }
}
