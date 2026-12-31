//! Claude Code.

use serde_json::{Value, json};

use super::{
    Failure, Reader, Task,
    event::{Activity, Event, Progress, Usage, file_name, is_tool, reading},
};

/// The user's own settings, servers and commands stay out.
const ALONE: [&str; 5] = ["--setting-sources", "", "--strict-mcp-config", "--disable-slash-commands", "--tools"];

/// How to start it. The prompt goes to its input, see [`message`].
pub(super) fn arguments(task: &Task, session: &str, is_new: bool) -> Vec<String> {
    let mut all = vec!["-p", "--model", &task.model];
    if !task.effort.is_empty() {
        all.extend(["--effort", &task.effort]);
    }
    all.extend(ALONE);
    let own = format!("Bash({} *)", task.program);
    let draws = !task.program.is_empty();
    if task.folder.is_some() && draws {
        all.extend(["Read,Write,Edit,Bash", "--allowedTools", &own, "--permission-mode", "acceptEdits"]);
        all.extend([if is_new { "--session-id" } else { "--resume" }, session]);
    } else {
        let tools = match (&task.folder, task.may_edit, task.may_search) {
            (Some(_), true, _) => "Read,Write,Edit",
            (Some(_), false, _) => "Read",
            (None, _, true) => "WebSearch",
            (None, _, false) => "",
        };
        all.extend([tools, "--no-session-persistence"]);
        if !tools.is_empty() {
            all.extend(["--allowedTools", tools]);
        }
    }
    all.extend(["--include-partial-messages", "--input-format", "stream-json"]);
    all.extend(["--output-format", "stream-json", "--verbose"]);
    all.into_iter().map(str::to_owned).collect()
}

/// A message as it reads them from its input.
pub(super) fn message(text: &str) -> String {
    format!("{}\n", json!({"type": "user", "message": {"role": "user", "content": text}}))
}

/// Reads what it prints.
#[derive(Debug, Default)]
pub(super) struct Claude {
    progress: Progress,
    result: Value,
    /// What the session cost so far. A session that goes on counts from its first start.
    dollars: f64,
}

impl Claude {
    pub fn new(has_page: bool, dollars: f64) -> Self {
        Self { progress: Progress::new(has_page), dollars, ..Self::default() }
    }

    fn streams(&mut self, event: &Value, events: &mut Vec<Event>) {
        let delta = &event["delta"];
        match (event["type"].as_str(), delta["type"].as_str()) {
            (Some("content_block_start"), _) if event["content_block"]["type"] == "text" => events.push(Event::Speaks),
            (Some("content_block_start"), _) if event["content_block"]["name"] == "Write" => events.push(Event::Writes),
            (Some("content_block_delta"), Some("input_json_delta")) => {
                events.extend(delta["partial_json"].as_str().map(|piece| Event::Piece(piece.to_owned())));
            }
            (Some("content_block_delta"), Some("text_delta")) => {
                events.extend(delta["text"].as_str().map(|words| Event::Words(words.to_owned())));
            }
            (Some("content_block_stop"), _) => events.push(Event::Spoke),
            _ => {}
        }
    }

    fn uses(&mut self, tool: &Value, events: &mut Vec<Event>) {
        let input = &tool["input"];
        let file = file_name(input["file_path"].as_str().unwrap_or_default());
        if is_tool(input["command"].as_str().unwrap_or_default()) || file.starts_with("tw-") || file.starts_with("args")
        {
            return;
        }
        let activity = match tool["name"].as_str() {
            Some("Bash") => Activity::TakesPhotos,
            Some("Read") => reading(file),
            Some("Write") => Activity::Draws,
            Some("Edit") => Activity::Edits,
            _ => Activity::ReadsPage,
        };
        self.progress.does(activity, events);
    }
}

impl Reader for Claude {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>) {
        match line["type"].as_str() {
            Some("stream_event") if line["parent_tool_use_id"].is_null() => self.streams(&line["event"], events),
            // the file is written, so the version on disk counts from here
            Some("user") => events.push(Event::Wrote),
            Some("assistant") => {
                for part in line["message"]["content"].as_array().into_iter().flatten() {
                    if part["type"] == "tool_use" {
                        self.uses(part, events);
                    }
                }
            }
            Some("result") => {
                self.result = line.clone();
                let total = line["total_cost_usd"].as_f64().unwrap_or_default();
                let dollars = if total >= self.dollars { total - self.dollars } else { total };
                self.dollars = total;
                events.push(Event::Used(Usage { tokens: 0, dollars }));
            }
            _ => {}
        }
    }

    fn session(&self) -> Option<&str> {
        self.result["session_id"].as_str()
    }

    fn answer(&self) -> Result<String, Failure> {
        let answer = self.result["result"].as_str().unwrap_or_default().trim();
        if self.result.is_null() || self.result["is_error"] == true {
            Err(Failure::Said(answer.to_owned()))
        } else {
            Ok(answer.to_owned())
        }
    }
}
