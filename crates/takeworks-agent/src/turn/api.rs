//! A model behind an API key. The app itself talks to it and runs its tools, in a process of its own.

use serde_json::{Value, json};

use super::{
    Failure, Reader, Task,
    event::{Activity, Event, Progress, Usage, file_name, is_photo, reading},
};

/// What the process reads from its input.
pub(super) fn job(task: &Task, session: Option<&str>, prompt: &str, spent: f64) -> Value {
    let memory = task.folder.as_ref().and(task.logs.as_ref()).zip(session);
    json!({
        "byok": task.agent == takeworks_settings::AgentId::Byok, "prompt": prompt, "model": task.model, "effort": task.effort, "dir": task.folder, "web": task.may_search,
        "memory": memory.map(|(logs, session)| logs.join(format!("{session}.json"))),
        "budget": task.price.limit - task.price.used - spent, "input_price": task.price.input, "output_price": task.price.output,
        "code": session.unwrap_or_default(),
    })
}

/// Reads what it prints.
#[derive(Debug, Default)]
pub(super) struct Api {
    progress: Progress,
    done: Option<String>,
    error: String,
}

impl Api {
    pub fn new(has_page: bool) -> Self {
        Self { progress: Progress::new(has_page), ..Self::default() }
    }

    fn uses(&mut self, line: &Value, events: &mut Vec<Event>) {
        let file = file_name(line["file"].as_str().unwrap_or_default());
        match line["name"].as_str() {
            Some("write_file" | "edit_file") if file == "index.html" => {
                self.progress.draws(line["done"] == true, events);
            }
            Some("run") if is_photo(line["command"].as_str().unwrap_or_default()) => {
                self.progress.does(Activity::TakesPhotos, events);
            }
            Some("read_file" | "search") => self.progress.does(reading(file), events),
            _ => {}
        }
    }
}

impl Reader for Api {
    fn read(&mut self, line: &Value, events: &mut Vec<Event>) {
        let text = |name: &str| line[name].as_str().unwrap_or_default().to_owned();
        match line["t"].as_str() {
            Some("fresh") => events.push(Event::Speaks),
            Some("text") => events.push(Event::Words(text("d"))),
            Some("cost") => {
                let count = |name: &str| line[name].as_u64().unwrap_or_default();
                let tokens = count("input").saturating_sub(count("cached")) + count("output");
                let dollars = line["usd"].as_f64().unwrap_or_default();
                events.extend([Event::Used(Usage { tokens, dollars }), Event::Spoke]);
            }
            Some("done") => {
                self.done = Some(text("text"));
                events.push(Event::Spoke);
            }
            Some("error") => self.error = text("text"),
            Some("again") => self.progress.does(Activity::Waits, events),
            Some("tool") => self.uses(line, events),
            _ => {}
        }
    }

    fn session(&self) -> Option<&str> {
        None
    }

    fn answer(&self) -> Result<String, Failure> {
        match &self.done {
            Some(answer) if self.error.is_empty() && !answer.is_empty() => Ok(answer.trim().to_owned()),
            _ if self.error == "TRAN" => Err(Failure::BudgetReached),
            _ => Err(Failure::Said(self.error.clone())),
        }
    }
}
