//! Bounded local evidence and a separate, allowlisted public problem description.
use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufRead, BufReader, Read},
    path::Path,
    sync::LazyLock,
};

use crate::{StepState, Video, diagnostics::hide};
use regex::Regex;
use serde::Serialize;

const FILE_COUNT: usize = 10;
const LINE_BYTES: u64 = 32 * 1024;
const LINES: usize = 8;
const WIDTH: usize = 700;
const PRIVATE_LIMIT: usize = 59_500;
const ISSUE_LIMIT: usize = 1800;
const NEW_ISSUE: &str = "https://github.com/takeworks/takeworks/issues/new?title=";

/// Only system labels supplied by the desktop. Version command output is untrusted.
pub struct System<'a> {
    /// System release.
    pub os: &'a str,
    /// Fixed name of the selected provider.
    pub agent: &'a str,
    /// Its version line.
    pub version: &'a str,
    /// App language code.
    pub language: &'a str,
}

fn version(raw: &str) -> &str {
    static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b[0-9]{1,5}(?:\.[0-9]{1,8}){1,4}\b").unwrap());
    NUMBER.find(raw.trim_start_matches('v')).map_or("unknown", |m| m.as_str())
}

/// Editable local text and the only text initially placed in the public draft.
#[derive(Serialize)]
pub struct Report {
    /// Never put this into an issue.
    pub private: String,
    /// Generated from fixed labels, never from log or conversation text.
    pub public: String,
    /// Public title.
    pub title: String,
}

// Classify errors from most specific to most general. Every keyword cause is worded as a guess.
fn diagnosis(error: &str) -> (&'static str, &'static str) {
    let lower = error.to_lowercase();
    for (terms, description, cause) in [
        (
            &["not a bot"][..],
            "YouTube blocked the download",
            "YouTube may be blocking automated requests from this network",
        ),
        (&["no speech", "too little speech"], "Too little speech", "The source may lack spoken audio"),
        (
            &["edge or google chrome", "microsoft edge", "google chrome"],
            "No browser for frames",
            "Microsoft Edge or Google Chrome may be missing; installing one may fix it",
        ),
        (
            &["captures frames is missing", "frames program", "takeworks-frames"],
            "Frames program missing",
            "The frames program may be missing or blocked by antivirus; installing TakeWorks again may fix it",
        ),
        (&["no shots", "no valid shots", "no visible shots"], "No shots selected", "The footage may not fit the cut"),
        (
            &["quota", "rate limit", "plan limit", "out of credits"],
            "Usage limit reached",
            "Agent quota may be exhausted",
        ),
        (
            &["not logged in", "login", "sign in", "unauthorized"],
            "Sign-in required",
            "Agent authentication may be missing or expired",
        ),
        (
            &["timed out", "timeout", "too long"],
            "Operation timed out",
            "A dependency or service may be slow or unavailable",
        ),
        (&["disk", "free space", "no space"], "Storage error", "Disk space may be insufficient"),
        (&["permission", "access denied"], "Access denied", "A file or system permission may be missing"),
        (
            &["download", "network", "connect"],
            "Connection or download failed",
            "The network or source may be unavailable",
        ),
        (
            &["codex error", "claude error", "antigravity error", "agent"],
            "Agent request failed",
            "The selected agent may have returned an error",
        ),
    ] {
        if terms.iter().any(|term| lower.contains(term)) {
            return (description, cause);
        }
    }
    (if error.is_empty() { "No recorded error" } else { "Operation failed" }, "Unknown")
}

fn bounded(raw: &str, limit: usize) -> String {
    hide(raw).chars().take(limit).collect()
}

fn cap_private(text: &mut String) {
    if let Some((byte, _)) = text.char_indices().nth(PRIVATE_LIMIT) {
        text.truncate(byte);
        text.push_str("\n[truncated]");
    }
}

fn format_time(t: Option<f64>) -> Option<String> {
    t.filter(|v| v.is_finite() && *v >= 0.0).map(|v| crate::diagnostics::utc(v as u64))
}

impl Report {
    /// Capture selected fields only, while the video is locked. No filesystem I/O.
    pub fn new(system: &System<'_>, video: Option<&Video>) -> Self {
        let header = format!(
            "TakeWorks {} | {} {} | {} {} | {}",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            version(system.os),
            system.agent,
            version(system.version),
            system.language
        );
        let step = video
            .and_then(|v| {
                v.steps.0.iter().find(|(_, s)| s.state == StepState::Stopped).map(|(k, _)| *k).or(v.current).or_else(
                    || {
                        let tool = v.error.as_deref()?.split_once(':')?.0.trim();
                        v.chosen_tools.iter().find(|(t, _)| t == tool).map(|(_, step)| *step)
                    },
                )
            })
            .map_or("unknown", |s| s.id());
        let error = video.and_then(|v| v.error.as_deref()).unwrap_or_default();
        let (description, cause) = diagnosis(error);
        let public = format!("{header}\nStep: {step}\nError: {description}\nLikely cause: {cause}");
        let title = format!("TakeWorks: {description} ({step})");
        let mut private = format!("{header}\nStep: {step}\nError: {}\n", bounded(error, 1400));
        if let Some(v) = video {
            if !v.shown_idea().trim().is_empty() {
                private += &format!("Request: {}\n", bounded(v.shown_idea(), 1800));
            }
            let started_steps: Vec<_> = v
                .steps
                .0
                .iter()
                .filter(|(_, s)| s.state != StepState::Waiting || s.started.is_some() || s.ended.is_some())
                .collect();
            if !started_steps.is_empty() {
                private += "Steps (UTC)\n";
                for (name, s) in started_steps {
                    match (format_time(s.started), format_time(s.ended)) {
                        (Some(a), Some(b)) => private += &format!("{} {:?} {a} to {b}\n", name.id(), s.state),
                        (Some(a), None) => private += &format!("{} {:?} {a}\n", name.id(), s.state),
                        (None, Some(b)) => private += &format!("{} {:?} to {b}\n", name.id(), s.state),
                        (None, None) => private += &format!("{} {:?}\n", name.id(), s.state),
                    }
                }
            }
            if !v.chosen_tools.is_empty() {
                private += "Chosen tools\n";
                for (tool, step) in v.chosen_tools.iter().take(32) {
                    private += &format!("{} {}\n", step.id(), bounded(tool, 100));
                }
            }
            if !v.failures.is_empty() {
                private += "Previous failures (may be resolved)\n";
                for failure in v.failures.iter().rev().take(10) {
                    private += &format!("{}\n", bounded(failure, WIDTH));
                }
            }
            if !v.messages.is_empty() {
                private += "Recent messages\n";
                for (i, m) in v.messages.iter().enumerate().skip(v.messages.len().saturating_sub(20)) {
                    let role = if m.from_user.0 { "User" } else { "App" };
                    private += &format!("Message {} ({role}): {}\n", i + 1, bounded(&m.text, 600));
                }
            }
        } else {
            private += "No video selected or video unavailable.\n";
        }
        cap_private(&mut private);
        Self { private, public, title }
    }

    /// Add recent text logs only. Do not follow links, descend into media or open settings.
    pub fn add_logs(&mut self, app: &Path, video: Option<&Path>) {
        for name in ["app.log", "app.previous.log"] {
            sample(&mut self.private, &app.join(name));
        }
        let Some(folder) = video.map(|p| p.join("logs")) else {
            cap_private(&mut self.private);
            return;
        };
        if !folder.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            cap_private(&mut self.private);
            return;
        }
        let Ok(files) = fs::read_dir(folder) else {
            cap_private(&mut self.private);
            return;
        };
        let mut recent = Vec::new();
        for entry in files.flatten().take(2048) {
            let path = entry.path();
            if entry.file_type().is_ok_and(|t| t.is_file())
                && matches!(path.extension().and_then(|x| x.to_str()), Some("txt" | "jsonl" | "log" | "json"))
            {
                recent.push((entry.metadata().and_then(|m| m.modified()).ok(), path));
            }
        }
        recent.sort_unstable_by(|a, b| b.cmp(a));
        for (_, path) in recent.into_iter().take(FILE_COUNT) {
            if self.private.chars().count() >= PRIVATE_LIMIT {
                break;
            }
            sample(&mut self.private, &path);
        }
        cap_private(&mut self.private);
    }
}

// Read complete lines in bounded chunks, retaining only the latest errors and tail.
// Discard oversized records rather than leaking a fragment detached from a secret label.
fn sample(out: &mut String, path: &Path) {
    if !path.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return;
    }
    let Ok(file) = File::open(path) else { return };
    let Ok(meta) = file.metadata() else { return };
    let mut reader = BufReader::new(file.take(meta.len()));
    let mut filter = crate::diagnostics::Redactor::default();
    let mut errors = VecDeque::new();
    let mut tail = VecDeque::new();
    let mut buf = Vec::new();
    let mut number = 0_u64;
    loop {
        buf.clear();
        let Ok(n) = reader.by_ref().take(LINE_BYTES).read_until(b'\n', &mut buf) else { break };
        if n == 0 {
            break;
        }
        number += 1;
        if n as u64 == LINE_BYTES && !buf.ends_with(b"\n") {
            if reader.skip_until(b'\n').is_err() {
                break;
            }
            continue;
        }
        let raw = String::from_utf8_lossy(&buf);
        let lower = raw.to_ascii_lowercase();
        let is_error =
            ["error", "failed", "exception", "panic", "denied", "stderr", "fatal"].iter().any(|s| lower.contains(s));
        let queue = if is_error { &mut errors } else { &mut tail };
        if queue.len() == LINES {
            queue.pop_front();
        }
        queue.push_back((number, filter.clean(raw.trim_end()).chars().take(WIDTH).collect::<String>()));
    }
    let name = bounded(&path.file_name().unwrap_or_default().to_string_lossy(), 80);
    for (i, text) in errors.into_iter().chain(tail) {
        out.push_str(&format!("{name}:{i} {text}\n"));
    }
}

/// Edited public fields only. Never pass a private report or agent answer here.
pub fn issue_url(title: &str, body: &str) -> String {
    use std::fmt::Write;
    fn push(url: &mut String, text: &str, max: usize) {
        for ch in hide(text).chars() {
            let start = url.len();
            for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    url.push(byte as char);
                } else {
                    let _ = write!(url, "%{byte:02X}");
                }
            }
            if url.len() > max {
                url.truncate(start);
                break;
            }
        }
    }
    let mut url = NEW_ISSUE.to_owned();
    push(&mut url, title, NEW_ISSUE.len() + 300);
    url.push_str("&body=");
    push(&mut url, body, ISSUE_LIMIT);
    url
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;

    fn report(video: Option<&Video>) -> Report {
        Report::new(&System { os: "version 12.3", agent: "Codex", version: "1.2.3 hidden.txt", language: "vi" }, video)
    }

    #[test]
    fn public_fields_exclude_messages_script_addresses_and_logs() {
        let video = Video {
            idea: "private intent".into(),
            script: vec!["private script".into()],
            error: Some("download private.mov https://video.invalid/signed".into()),
            messages: vec![Message { text: "private chat".into(), ..Message::default() }],
            ..Video::default()
        };
        let mut result = report(Some(&video));
        result.private.push_str("private log");
        assert!(result.private.contains("private chat"));
        let url = issue_url(&result.title, &result.public);
        for bad in ["private", "invalid", "signed", "hidden.txt"] {
            assert!(!url.contains(bad));
        }
        assert!(result.public.contains("download failed"));
    }

    #[test]
    fn diagnosis_prefers_specific_matches_and_phrases_causes_as_guesses() {
        let (desc, cause) = diagnosis("download failed: Sign in to confirm you're not a bot");
        assert_eq!(desc, "YouTube blocked the download");
        assert!(cause.contains("may"));

        let (desc, cause) = diagnosis("Codex error: Not logged in");
        assert_eq!(desc, "Sign-in required");
        assert!(cause.contains("may"));

        let (desc, cause) = diagnosis("Please login to continue");
        assert_eq!(desc, "Sign-in required");
        assert!(cause.contains("may"));

        let (desc, cause) = diagnosis("The program that captures frames is missing. Install TakeWorks again");
        assert_eq!(desc, "Frames program missing");
        assert!(cause.contains("may"));
        let (desc, cause) = diagnosis("Could not capture the frame: Microsoft Edge or Google Chrome is not installed");
        assert_eq!(desc, "No browser for frames");
        assert!(cause.contains("may"));

        for err in ["Codex error: exited 1", "Claude error: failed", "Antigravity error: stopped"] {
            let (desc, cause) = diagnosis(err);
            assert_eq!(desc, "Agent request failed", "{err}");
            assert!(cause.contains("may"), "{err}");
        }
    }

    #[test]
    fn missing_damaged_and_huge_files_leave_bounded_evidence() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let mut result = report(None);
        result.add_logs(root, Some(root));
        fs::create_dir(root.join("logs")).unwrap();
        fs::write(root.join("app.log"), b"app error \xff\n").unwrap();
        fs::write(
            root.join("logs/test.jsonl"),
            format!("failed early\n{}\n{}end\n", "A".repeat(2_000_000), "line\n".repeat(5000)),
        )
        .unwrap();
        result.add_logs(root, Some(root));
        assert!(result.private.contains("test.jsonl:1 failed early"));
        assert!(result.private.contains("test.jsonl:5003 end"));
        assert!(result.private.contains("app error"));
        fs::write(
            root.join("logs/old.txt"),
            "Authorization:\nSensitive\n-----BEGIN PRIVATE KEY-----\nSensitive\n-----END PRIVATE KEY-----\n",
        )
        .unwrap();
        result.add_logs(root, Some(root));
        assert!(!result.private.contains("Sensitive"));
        assert!(result.private.len() < 6000);
    }

    #[test]
    fn sample_keeps_eight_lines_of_700_chars_and_caps_total_under_60000() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::create_dir(root.join("logs")).unwrap();
        let mut lines = String::new();
        for i in 1..=12 {
            lines.push_str(&format!("error {i} {}\n", "x ".repeat(400)));
            lines.push_str(&format!("tail {i} {}\n", "y ".repeat(400)));
        }
        fs::write(root.join("logs/one.log"), &lines).unwrap();
        let mut result = report(None);
        result.add_logs(root, Some(root));
        assert!(
            !result.private.contains("error 4 ")
                && result.private.contains("error 5 ")
                && result.private.contains("error 12 ")
        );
        assert!(
            !result.private.contains("tail 4 ")
                && result.private.contains("tail 5 ")
                && result.private.contains("tail 12 ")
        );
        let long_line = result.private.lines().find(|l| l.contains("error 12 ")).unwrap();
        assert!(long_line.chars().count() > 500 && long_line.chars().count() <= WIDTH + 30);

        for i in 0..FILE_COUNT {
            fs::write(root.join(format!("logs/many-{i}.log")), &lines).unwrap();
        }
        let mut huge = report(None);
        huge.add_logs(root, Some(root));
        assert!(huge.private.chars().count() < 60_000);
    }

    #[test]
    fn resolves_step_from_error_tool_and_omits_empty_sections_and_unstarted_steps() {
        let mut video = Video {
            idea: "cat video".into(),
            error: Some("write_script: Codex error: stream disconnected".into()),
            chosen_tools: vec![("write_script".into(), crate::StepName::Script)],
            ..Video::default()
        };
        video
            .steps
            .0
            .insert(crate::StepName::Sources, crate::Step { state: StepState::Waiting, ..crate::Step::default() });
        video.steps.0.insert(
            crate::StepName::Script,
            crate::Step { state: StepState::Running, started: Some(1_700_000_000.0), ..crate::Step::default() },
        );
        let result = report(Some(&video));
        assert!(result.title.ends_with("(script)"), "{}", result.title);
        assert!(result.public.contains("Step: script"));
        assert!(!result.private.contains("Waiting None to None"));
        assert!(!result.private.contains("Recent messages"));
        assert!(!result.private.contains("Previous failures"));
        assert!(result.private.contains("Steps (UTC)"));
        assert!(result.private.contains("script Running 2023-11-14 22:13:20Z"));
    }

    #[test]
    fn issue_fits_even_when_every_letter_needs_encoding() {
        let url = issue_url("Lỗi", &"ắ".repeat(5000));
        assert!(url.len() <= ISSUE_LIMIT);
        assert!(url.ends_with("%E1%BA%AF"));
        assert!(url.starts_with(NEW_ISSUE));
    }
}
