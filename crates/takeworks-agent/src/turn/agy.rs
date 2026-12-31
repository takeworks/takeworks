//! Google Antigravity, `agy`.

use serde_json::Value;

use super::{
    Failure, Reader, Task,
    event::{Activity, Event, Progress, Usage, file_name, is_photo, is_tool, reading},
};

const WRITERS: [&str; 5] =
    ["write_file", "edit_file", "replace_file_content", "multi_replace_file_content", "write_to_file"];
/// Said when it tried something it may not do. It stops there, but goes on when told to.
pub(super) const GO_ON: &str = "That command is not allowed, so the app blocked it. Do not try it again: use your own tools to read and edit files, then finish the work and answer.";
/// Said before a question that needs the web.
pub(super) const SEARCH: &str =
    "Only use your own search_web tool, no MCP tools. Links that redirect are fine, the app opens them itself.\n\n";

/// How to start it. The prompt goes into the command: it takes it nowhere else.
pub(super) fn arguments(task: &Task, session: Option<&str>, prompt: &str) -> Vec<String> {
    let mut all: Vec<String> = ["--no-server", "--sandbox", "--mode", "accept-edits", "--disable-slash-commands"]
        .into_iter()
        .chain(["--output-format", "stream-json", "--model", &task.model])
        .map(str::to_owned)
        .collect();
    if !task.effort.is_empty() {
        all.extend(["--effort".into(), task.effort.clone()]);
    }
    if task.folder.is_some() {
        all.extend(["--settings".into(), crate::Shell::of("agy").agy_settings().to_string()]);
    }
    if let Some(session) = session {
        all.extend(["--conversation".into(), session.to_owned()]);
    }
    all.push(format!("--print={prompt}"));
    all
}

/// Reads what it prints.
#[derive(Debug, Default)]
pub(super) struct Agy {
    progress: Progress,
    step: Option<u64>,
    said: String,
    session: Option<String>,
    result: Value,
}

impl Agy {
    pub fn new(has_page: bool) -> Self {
        Self { progress: Progress::new(has_page), ..Self::default() }
    }

    fn step(&mut self, update: &Value, events: &mut Vec<Event>) {
        let is_done = update["state"] == "DONE";
        if update["step_type"] == "agent_response" {
            if let Some(words) = update["text_delta"].as_str().filter(|words| !words.is_empty()) {
                let step = update["step_index"].as_u64();
                if self.step != step {
                    self.step = step;
                    self.said.clear();
                    events.push(Event::Speaks);
                }
                self.said.push_str(words);
                events.push(Event::Words(words.to_owned()));
            }
            if is_done {
                events.push(Event::Spoke);
            }
            return;
        }
        let Some(tool) = update["tool_name"].as_str().filter(|name| !name.is_empty()) else { return };
        let input = &update["tool_info"]["parameters"];
        let command = input["CommandLine"].as_str().unwrap_or_default();
        let target = input["Path"].as_str().filter(|path| !path.is_empty()).unwrap_or(command);
        let file = file_name(target);
        if tool == "run_command" && is_photo(command) {
            self.progress.does(Activity::TakesPhotos, events);
        } else if WRITERS.contains(&tool) && file == "index.html" {
            self.progress.draws(is_done, events);
        } else if !is_tool(target) {
            self.progress.does(reading(file), events);
        }
    }
}

impl Reader for Agy {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>) {
        match line["event"].as_str() {
            Some("init") => self.session = line["conversation_id"].as_str().map(str::to_owned),
            Some("result") => {
                self.result = line["result"].clone();
                let count = |name: &str| self.result["usage"][name].as_u64().unwrap_or_default();
                let tokens = count("input_tokens") + count("output_tokens");
                events.push(Event::Used(Usage { tokens, dollars: 0.0 }));
            }
            _ => self.step(&line["step_update"], events),
        }
    }

    fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    fn answer(&self) -> Result<String, Failure> {
        let answer = self.result["response"].as_str().unwrap_or_default().trim();
        if self.result["status"] == "SUCCESS" && !answer.is_empty() {
            // it returns every remark it made on the way; only the last one is the answer
            let last = self.said.trim();
            return Ok(if !last.is_empty() && answer.ends_with(last) { last } else { answer }.to_owned());
        }
        let was_denied = self.result["denied_actions"].as_array().is_some_and(|all| !all.is_empty());
        if was_denied {
            return Err(Failure::Denied);
        }
        Err(Failure::Said(self.result["error"].as_str().unwrap_or_default().to_owned()))
    }
}
