//! Runs an agent's program for a short question.

use std::{path::PathBuf, process::Stdio, time::Duration};

use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

const PATIENCE: Duration = Duration::from_secs(20);

/// Keeps Windows from opening a console window for a program that runs in the background.
#[cfg(windows)]
pub const NO_WINDOW: u32 = 0x0800_0000;

/// Runs a program without a console window. Only Windows would show one.
pub fn hide_window(_command: &mut Command) {
    #[cfg(windows)]
    _command.creation_flags(NO_WINDOW);
}

/// The file behind a program name. On Windows, npm installs programs as `.cmd` files.
pub(crate) fn find(name: &str, search_path: &str) -> Option<PathBuf> {
    let endings: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
    let folders: Vec<PathBuf> = std::env::split_paths(search_path).collect();
    let file =
        folders.iter().flat_map(|f| endings.iter().map(move |e| f.join(format!("{name}{e}")))).find(|f| f.is_file());
    if name != "cursor-agent" || file.is_some() {
        return file;
    }
    // Both Cursor and Grok ship "agent". Only follow an alias installed under Cursor's own bin tree.
    let alias = find("agent", search_path)?;
    let target = alias.canonicalize().ok()?;
    target.components().any(|part| part.as_os_str() == ".cursor" || part.as_os_str() == "cursor-agent").then_some(alias)
}

/// A program looked up in `search_path`, which it also gets as its own.
pub fn command(name: &str, search_path: &str) -> Command {
    let program = if cfg!(windows) || name == "cursor-agent" { find(name, search_path) } else { None };
    let mut command = Command::new(program.unwrap_or_else(|| name.into()));
    command.env("PATH", search_path);
    hide_window(&mut command);
    command
}

/// Where programs are looked for, and the variables they must not see.
#[derive(Debug, Clone)]
pub(crate) struct Programs {
    /// Folders separated the way the system does it, by `:` or `;`.
    pub search_path: String,
}

impl Programs {
    /// Whether a program is installed.
    pub fn has(&self, name: &str) -> bool {
        find(name, &self.search_path).is_some()
    }

    /// Whether the command ends well.
    pub async fn succeeds(&self, name: &str, args: &[&str]) -> bool {
        let done = self.command(name, args).stdout(Stdio::null()).status();
        matches!(timeout(PATIENCE, done).await, Ok(Ok(status)) if status.success())
    }

    /// Everything the command prints. Empty when it cannot run or takes too long.
    pub async fn output(&self, name: &str, args: &[&str]) -> String {
        match timeout(PATIENCE, self.command(name, args).output()).await {
            Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).into_owned(),
            _ => String::new(),
        }
    }

    /// Sends JSON lines and returns the first answer that `pick` accepts.
    pub async fn ask<T>(
        &self,
        name: &str,
        args: &[&str],
        lines: &[Value],
        pick: impl Fn(&Value) -> Option<T>,
    ) -> Option<T> {
        let mut child = self.command(name, args).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().ok()?;
        let (mut input, output) = (child.stdin.take()?, child.stdout.take()?);
        let conversation = async {
            for line in lines {
                input.write_all(format!("{line}\n").as_bytes()).await.ok()?;
            }
            let mut answers = BufReader::new(output).lines();
            while let Some(answer) = answers.next_line().await.ok()? {
                if let Some(found) = serde_json::from_str(&answer).ok().and_then(|a| pick(&a)) {
                    return Some(found);
                }
            }
            None
        };
        timeout(PATIENCE, conversation).await.ok().flatten()
    }

    fn command(&self, name: &str, args: &[&str]) -> Command {
        let mut command = command(name, &self.search_path);
        command.args(args).current_dir(std::env::temp_dir());
        // the agents use the user's own login, not keys that happen to be in the environment
        for (key, _) in std::env::vars_os() {
            if ["ANTHROPIC_", "CLAUDE", "ELEVENLABS_"].iter().any(|start| key.to_string_lossy().starts_with(start)) {
                command.env_remove(key);
            }
        }
        command.stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        command
    }
}
