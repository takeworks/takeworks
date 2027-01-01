//! Grok Build and Cursor Agent both accept a prompt on stdin and emit one JSON result.
use super::{Event, Failure, Reader, Task, Usage};
use serde_json::Value;
use takeworks_settings::AgentId;

pub(super) fn arguments(task: &Task, session: Option<&str>) -> Vec<String> {
    let mut args = vec!["--output-format".to_owned(), "json".into(), "--sandbox".into(), "enabled".into()];
    if !task.model.is_empty() && task.model != "auto" {
        args.extend(["--model".into(), task.model.clone()]);
    }
    if let Some(id) = session {
        args.extend(["--resume".into(), id.into()]);
    }
    if task.agent == AgentId::Grok {
        args.extend([
            "--no-memory".into(),
            "--no-subagents".into(),
            "--permission-mode".into(),
            if task.may_edit { "acceptEdits" } else { "plan" }.into(),
        ]);
        if !task.may_search {
            args.push("--disable-web-search".into());
        }
        if task.folder.is_some() && !task.program.is_empty() {
            for action in ["photo", "run", "wait", "call"] {
                args.extend(["--allow".into(), format!("Bash({} {action}*)", task.program)]);
            }
        }
    } else if !task.may_edit {
        args.extend(["--mode".into(), "ask".into()]);
    }
    args.push("-p".into());
    args
}

#[derive(Default)]
pub(super) struct Headless {
    text: String,
    session: Option<String>,
    error: Option<String>,
}

impl Reader for Headless {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>) {
        let string = |key: &str| line[key].as_str().filter(|s| !s.trim().is_empty());
        if line["is_error"] == true || line["type"] == "error" || !line["error"].is_null() && line["error"] != false {
            self.error = Some(
                string("message")
                    .or_else(|| string("error"))
                    .or_else(|| string("result"))
                    .unwrap_or("The CLI reported an error")
                    .into(),
            );
            return;
        }
        if let Some(id) = string("sessionId").or_else(|| string("session_id")) {
            self.session = Some(id.into());
        }
        let Some(text) = string("text").or_else(|| string("result")) else { return };
        self.text = text.trim().into();
        events.extend([Event::Speaks, Event::Words(text.into()), Event::Spoke]);
        let usage = &line["usage"];
        let count = |a: &str, b: &str| usage[a].as_u64().or_else(|| usage[b].as_u64()).unwrap_or_default();
        let tokens = count("inputTokens", "input_tokens").saturating_add(count("outputTokens", "output_tokens"));
        if tokens > 0 {
            events.push(Event::Used(Usage { tokens, dollars: 0.0 }));
        }
    }
    fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }
    fn answer(&self) -> Result<String, Failure> {
        if let Some(e) = &self.error {
            return Err(Failure::Said(e.clone()));
        }
        if self.text.is_empty() {
            return Err(Failure::Said(String::new()));
        }
        Ok(self.text.clone())
    }
}
