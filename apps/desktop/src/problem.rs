//! Desktop commands for local problem reports. No issue submission or background summary.
use serde_json::{Value, json};
use std::{path::PathBuf, time::Duration};
use takeworks_settings::AgentId;
use takeworks_video::{
    Video,
    diagnostics::hide,
    report::{Report, System, issue_url},
};

use crate::{
    commands::{Reply, bad_request, refuse},
    gateway::Gateway,
};

async fn version(program: &str, args: &[&str], path: &str) -> String {
    let mut command = takeworks_agent::command(program, path);
    command.args(args).kill_on_drop(true).stdin(std::process::Stdio::null());
    match tokio::time::timeout(Duration::from_secs(3), command.output()).await {
        Ok(Ok(result)) if result.status.success() => String::from_utf8_lossy(&result.stdout).into_owned(),
        _ => String::new(),
    }
}

/// What went wrong in the chat before there was a video. It is told the way a video tells it.
fn failed_in_chat(input: &Value) -> Option<Video> {
    let error = input["error"].as_str().filter(|error| !error.trim().is_empty())?;
    let idea = input["request"].as_str().unwrap_or_default().to_owned();
    Some(Video { idea, error: Some(error.to_owned()), ..Video::default() })
}

async fn collect(c: &Gateway, id: Option<&str>, failed: Option<Video>) -> Reply {
    let crew = &c.desk.crew;
    let agent = crew.agent().ok();
    let path = &crew.search_path;
    #[cfg(target_os = "macos")]
    let os = version("/usr/bin/sw_vers", &["-productVersion"], path);
    #[cfg(windows)]
    let os = version("cmd.exe", &["/D", "/C", "ver"], path);
    #[cfg(not(any(windows, target_os = "macos")))]
    let os = version("uname", &["-r"], path);
    let cli = async {
        match agent {
            Some(AgentId::Api | AgentId::Byok) => env!("CARGO_PKG_VERSION").to_owned(),
            Some(id) => version(id.program(), &["--version"], path).await,
            None => String::new(),
        }
    };
    let (os, version) = tokio::join!(os, cli);
    let system = System {
        os: &os,
        agent: agent.map_or("unknown", AgentId::id),
        version: &version,
        language: crew.language().name(),
    };
    let production = id.and_then(|id| c.desk.productions.get(id));
    let mut report = match (&failed, &production) {
        (Some(failed), _) => Report::new(&system, Some(failed)),
        (None, Some(p)) => p.read(|v| Report::new(&system, Some(v))),
        (None, None) => Report::new(&system, None),
    };
    let folder = production.map(|p| p.folder());
    let app = c.folders.library.with_file_name("diagnostics");
    tokio::task::spawn_blocking(move || {
        report.add_logs(&app, folder.as_deref());
        json!(report)
    })
    .await
    .map_err(|_| refuse("Could not collect diagnostics"))
}

pub async fn handle(c: &Gateway, input: Value) -> Reply {
    let text = || input["text"].as_str().ok_or_else(bad_request);
    match input["action"].as_str() {
        Some("collect") => collect(c, input["id"].as_str(), failed_in_chat(&input["failed"])).await,
        Some("summary") => Ok(json!({"summary":c.desk.crew.problem_summary(text()?).await})),
        Some("clean") => Ok(json!({"text":hide(text()?)})),
        Some("save") => {
            let content = text()?;
            let Some(path) = crate::save_dialog::report().await? else {
                return Ok(json!({"saved":false}));
            };
            save(path, content).await
        }
        Some("preview") => Ok(json!({"url":issue_url(input["title"].as_str().ok_or_else(bad_request)?,text()?)})),
        _ => Err(bad_request()),
    }
}

async fn save(path: PathBuf, content: &str) -> Reply {
    let clean = hide(content);
    let failed = || refuse("Could not save the report");
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        use std::io::Write;
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().ok_or_else(|| std::io::Error::other("No parent"))?)?;
        file.write_all(clean.as_bytes())?;
        file.persist(path)?;
        Ok(())
    })
    .await
    .map_err(|_| failed())?
    .map_err(|_| failed())?;
    Ok(json!({"saved":true}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn saves_the_edited_text_without_a_summary_and_masks_new_credentials() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("edited.txt");
        let reply = save(file.clone(), "My correction\napi_key=Sensitive").await.unwrap();
        assert_eq!(reply["saved"], true);
        let text = std::fs::read_to_string(file).unwrap();
        assert!(text.contains("My correction") && !text.contains("Sensitive"));
    }

    #[test]
    fn a_failure_in_the_chat_is_reported_without_a_video() {
        let system = System { os: "", agent: "codex", version: "", language: "English" };
        let failed =
            json!({"error": "Codex error: usage limit, token=Sensitive", "request": "learn https://a.invalid/v"});
        let report = Report::new(&system, failed_in_chat(&failed).as_ref());
        assert!(report.private.contains("usage limit") && report.private.contains("Request: learn"));
        assert!(!report.private.contains("Sensitive") && !report.public.contains("a.invalid"));
        assert!(failed_in_chat(&json!({"error": " "})).is_none() && failed_in_chat(&Value::Null).is_none());
    }

    #[test]
    fn public_link_has_one_body_and_valid_vietnamese_even_when_shortened() {
        let url = issue_url("Lỗi &body=test", &"Mất hình ở bước cuối. ".repeat(300));
        let parsed = tauri::Url::parse(&url).unwrap();
        let fields: Vec<_> = parsed.query_pairs().collect();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].1, "Lỗi &body=test");
        assert!(fields[1].1.starts_with("Mất hình") && !fields[1].1.contains('�'));
        assert!(url.len() <= 1800);
    }
}
