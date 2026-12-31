//! The panels of the system: where to save an exported video, and which folders to link.
use std::{path::PathBuf, sync::OnceLock};
use tauri::{AppHandle, Manager};

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Called once the window exists. Without a window (`--server-only`) there is no panel to show.
pub fn ready(a: AppHandle) {
    let _ = APP.set(a);
}

/// Hides the window while the screen is recorded, and brings it back.
pub fn show_window(is_seen: bool) {
    if let Some(window) = APP.get().and_then(|app| app.get_webview_window("main")) {
        let _ = if is_seen { window.show().and_then(|()| window.set_focus()) } else { window.hide() };
    }
}

/// A title turned into a file name that Finder accepts.
pub fn file_name(title: &str) -> String {
    let s: String =
        title.chars().map(|c| if c.is_control() || matches!(c, '/' | '\\' | ':') { ' ' } else { c }).collect();
    let s: String = s.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('.').chars().take(80).collect();
    format!("{}.mp4", if s.trim().is_empty() { "video" } else { s.trim() })
}

/// The panel may leave out the extension or keep another one; the file is always an MP4.
fn with_mp4(p: PathBuf) -> PathBuf {
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp4")) {
        return p;
    }
    let mut s = p.into_os_string();
    s.push(".mp4");
    s.into()
}

/// `{"path": "..."}` when chosen, `{"cancelled": true}` when closed, `{"unavailable": true}` without a window.
pub async fn ask(title: &str) -> serde_json::Value {
    let Some(w) = APP.get().and_then(|a| a.get_webview_window("main")) else {
        return serde_json::json!({"unavailable": true});
    };
    let panel = rfd::AsyncFileDialog::new().set_parent(&w).set_file_name(file_name(title)).add_filter("MP4", &["mp4"]);
    match panel.save_file().await {
        Some(f) => serde_json::json!({"path": with_mp4(f.path().to_path_buf()).to_string_lossy()}),
        None => serde_json::json!({"cancelled": true}),
    }
}

/// Folders the user picks. `None` without a window. Empty when the panel was closed.
pub async fn ask_folders(title: &str, several: bool) -> Option<Vec<PathBuf>> {
    let w = APP.get()?.get_webview_window("main")?;
    let panel = rfd::AsyncFileDialog::new().set_parent(&w).set_title(title);
    let chosen =
        if several { panel.pick_folders().await } else { panel.pick_folder().await.map(|folder| vec![folder]) };
    Some(chosen.unwrap_or_default().iter().map(|folder| folder.path().to_path_buf()).collect())
}

/// Only the native panel chooses where a diagnostic file can be written.
pub async fn report() -> Result<Option<PathBuf>, crate::commands::Refusal> {
    let window = APP
        .get()
        .and_then(|app| app.get_webview_window("main"))
        .ok_or_else(|| crate::commands::refuse("File saving is unavailable. Copy the report instead."))?;
    let selected = rfd::AsyncFileDialog::new()
        .set_parent(&window)
        .set_file_name("TakeWorks-report.txt")
        .add_filter("Text", &["txt"])
        .save_file()
        .await;
    Ok(selected.map(|f| f.path().to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe() {
        assert_eq!(file_name("AC/DC: live\n2026"), "AC DC live 2026.mp4");
        assert_eq!(file_name(" ... "), "video.mp4");
        assert_eq!(file_name("Vì sao mèo sợ nước?"), "Vì sao mèo sợ nước?.mp4");
        assert_eq!(with_mp4("/a/b v1.2".into()), PathBuf::from("/a/b v1.2.mp4"));
        assert_eq!(with_mp4("/a/b.MP4".into()), PathBuf::from("/a/b.MP4"));
    }
}
