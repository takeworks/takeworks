//! Devin, which only answers short questions with a cheap model.

use std::{process::Stdio, time::Duration};

use takeworks_programs::{Group, last_words};
use tokio::{process::Command, time::timeout};

use super::TurnError;
use crate::process::find;

const MODEL: &str = "deepseek-v4-1-flash-1214";
const PATIENCE: Duration = Duration::from_secs(300);

/// Asks Devin in an empty folder. None: it is not installed. The answer is what it printed, right or wrong.
pub async fn ask_devin(prompt: &str, effort: &str, search_path: &str) -> Result<Option<String>, TurnError> {
    let Some(program) = find("devin", search_path) else { return Ok(None) };
    let folder = tempfile::tempdir()?;
    std::fs::write(folder.path().join("request.md"), prompt)?;
    let model = format!("{MODEL}-{effort}");
    let child = Command::from(takeworks_programs::command(program))
        .args(["-p", "--prompt-file", "request.md", "--model", &model])
        .args(["--respect-workspace-trust", "false", "--permission-mode", "normal"])
        .env("PATH", search_path)
        .current_dir(folder.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let group = Group::new(child.id());
    let output = timeout(PATIENCE, child.wait_with_output())
        .await
        .map_err(|_| TurnError::TooSlow(PATIENCE.as_secs() / 60))??;
    group.ended();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    // without an answer, its errors say why
    Ok(Some(if printed.trim().is_empty() { last_words(&String::from_utf8_lossy(&output.stderr)) } else { printed }))
}
