//! Answers the user can click instead of typing.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One clickable answer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    /// What the button says.
    pub name: String,
    /// What it would mean for the video.
    #[serde(rename = "captions")]
    pub detail: String,
}

/// Up to four usable answers from what an agent sent. With fewer than two there is nothing to
/// choose, so the list is empty and the user types instead.
pub fn replies(sent: &Value) -> Vec<Reply> {
    let text = |item: &Value, key: &str, max: usize| -> String {
        let text = match &item[key] {
            Value::String(text) => text.clone(),
            Value::Null | Value::Bool(false) => String::new(),
            other => other.to_string(),
        };
        text.trim().chars().take(max).collect()
    };
    let mut found: Vec<Reply> = Vec::new();
    for item in sent.as_array().into_iter().flatten() {
        let name = text(item, "name", 80);
        if !name.is_empty() && found.iter().all(|reply| reply.name != name) {
            found.push(Reply { name, detail: text(item, "captions", 160) });
        }
    }
    found.truncate(4);
    if found.len() > 1 { found } else { Vec::new() }
}
