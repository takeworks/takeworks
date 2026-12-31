//! Keeps the app up to date: looks for a newer version, downloads it quietly, and installs it when the user says so.
//! Every download is checked against the public key in `tauri.conf.json`, so only our own builds can be installed.
use std::{
    sync::{Mutex, OnceLock, PoisonError},
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_updater::{Update, UpdaterExt};

const FIRST_CHECK: Duration = Duration::from_secs(20);
const BETWEEN_CHECKS: Duration = Duration::from_secs(6 * 60 * 60);
const BETWEEN_LOOKS: Duration = Duration::from_secs(10);
const ANSWER_WITHIN: Duration = Duration::from_secs(20);

/// The window that says a new version is ready.
pub const WINDOW: &str = "update";

static APP: OnceLock<AppHandle> = OnceLock::new();
static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);

enum Stage {
    Idle,
    Checking,
    UpToDate,
    Downloading { version: String, percent: u8 },
    Ready { update: Box<Update>, file: Vec<u8> },
    Installing { version: String },
    Failed(&'static str),
}

impl Stage {
    fn describe(&self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Self::Idle => json!({"stage": "idle"}),
            Self::Checking => json!({"stage": "checking"}),
            Self::UpToDate => json!({"stage": "up_to_date"}),
            Self::Downloading { version, percent } => {
                json!({"stage": "downloading", "version": version, "percent": percent})
            }
            Self::Ready { update, .. } => {
                json!({"stage": "ready", "version": update.version, "notes": update.body.as_deref().unwrap_or("")})
            }
            Self::Installing { version } => json!({"stage": "installing", "version": version}),
            Self::Failed(reason) => json!({"stage": "failed", "error": reason}),
        }
    }

    fn is_busy(&self) -> bool {
        matches!(self, Self::Checking | Self::Downloading { .. } | Self::Ready { .. } | Self::Installing { .. })
    }
}

fn stage() -> std::sync::MutexGuard<'static, Stage> {
    STAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the interface shows: the running version and how far an update has come.
pub fn status() -> serde_json::Value {
    let mut status = stage().describe();
    let version = APP.get().map(|a| a.package_info().version.to_string());
    status["available"] = version.is_some().into();
    status["current"] = version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").into()).into();
    status
}

/// The version that is downloaded and only needs a restart.
pub fn ready_version() -> Option<String> {
    match &*stage() {
        Stage::Ready { update, .. } => Some(update.version.clone()),
        _ => None,
    }
}

/// Called once the window exists. `allowed` is asked before every automatic check, so the switch in Settings works at once.
pub fn start(app: AppHandle, allowed: impl Fn() -> bool + Send + 'static) {
    let _ = APP.set(app);
    tokio::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if allowed() {
                check();
            }
            tokio::time::sleep(BETWEEN_CHECKS).await;
        }
    });
}

/// Looks for a newer version and downloads it. Does nothing when a check or a download is already under way.
/// The stage changes before this returns, so whoever asks next never sees the result of the previous check.
pub fn check() {
    let Some(app) = APP.get() else { return };
    let mut now = stage();
    if !now.is_busy() {
        *now = Stage::Checking;
        // the menu calls this from the main thread, where `tokio::spawn` would find no runtime
        tauri::async_runtime::spawn(finish_check(app));
    }
}

async fn finish_check(app: &AppHandle) {
    let next = find_and_download(app).await.unwrap_or_else(|(reason, detail)| {
        takeworks_video::diagnostic!("update: {reason} ({detail})");
        Stage::Failed(reason)
    });
    let is_ready = matches!(next, Stage::Ready { .. });
    *stage() = next;
    if is_ready {
        // a restart would stop a video, so the question can wait for it
        while crate::is_working().await {
            tokio::time::sleep(BETWEEN_LOOKS).await;
        }
        ask(app);
    }
}

/// Opens the window that asks for the restart. It does not take the keyboard from whatever the user is doing.
fn ask(app: &AppHandle) {
    if app.get_webview_window(WINDOW).is_some() {
        return;
    }
    let page = format!("http://127.0.0.1:{}/?update-window", crate::port());
    let Ok(page) = tauri::Url::parse(&page) else { return };
    let window = WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::External(page))
        .title("TakeWorks")
        .inner_size(420.0, 400.0)
        .resizable(false)
        .minimizable(false)
        .maximizable(false)
        .center()
        .focused(false);
    #[cfg(target_os = "macos")]
    let window = window.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    if let Err(e) = window.build() {
        takeworks_video::diagnostic!("update: no window ({e})");
    }
}

/// The user decides later. The new version stays ready in the sidebar and the menu bar.
pub fn postpone() {
    if let Some(window) = APP.get().and_then(|app| app.get_webview_window(WINDOW)) {
        let _ = window.close();
    }
}

async fn find_and_download(app: &AppHandle) -> Result<Stage, (&'static str, String)> {
    const NOT_REACHED: &str = "Could not check for updates. Check your internet connection and try again";
    const NO_RELEASE: &str = "No update was found. Try again later";
    const NOT_DOWNLOADED: &str = "The update could not be downloaded. TakeWorks stays on this version";
    let updater = app.updater_builder().timeout(ANSWER_WITHIN);
    #[cfg(debug_assertions)]
    let updater = match std::env::var("TAKEWORKS_UPDATES").ok().and_then(|feed| feed.parse().ok()) {
        Some(feed) => updater.endpoints(vec![feed]).map_err(|e| (NOT_REACHED, e.to_string()))?,
        None => updater,
    };
    let updater = updater.build().map_err(|e| (NOT_REACHED, e.to_string()))?;
    let Some(update) = updater.check().await.map_err(|e| {
        let reason = if matches!(e, tauri_plugin_updater::Error::ReleaseNotFound) { NO_RELEASE } else { NOT_REACHED };
        (reason, e.to_string())
    })?
    else {
        return Ok(Stage::UpToDate);
    };
    let mut received = 0u64;
    let version = update.version.clone();
    *stage() = Stage::Downloading { version: version.clone(), percent: 0 };
    let progress = |chunk: usize, total: Option<u64>| {
        received += chunk as u64;
        *stage() = Stage::Downloading { version: version.clone(), percent: percent(received, total) };
    };
    let file = update.download(progress, || {}).await.map_err(|e| (NOT_DOWNLOADED, e.to_string()))?;
    Ok(Stage::Ready { update: Box::new(update), file })
}

fn percent(received: u64, total: Option<u64>) -> u8 {
    total.filter(|t| *t > 0).map_or(0, |t| (received.saturating_mul(100) / t).min(100) as u8)
}

/// Swaps in the downloaded version and starts it. Refuses while a video is being made, because a restart would stop it.
pub async fn install() -> Result<(), &'static str> {
    if crate::is_working().await {
        return Err("A video is still being made. Update when it is done");
    }
    let Some(app) = APP.get() else { return Err("Updates need the TakeWorks window") };
    let (update, file) = {
        let mut now = stage();
        match std::mem::replace(&mut *now, Stage::Idle) {
            Stage::Ready { update, file } => {
                *now = Stage::Installing { version: update.version.clone() };
                (update, file)
            }
            other => {
                *now = other;
                return Err("There is no update to install yet");
            }
        }
    };
    let result = tokio::task::spawn_blocking(move || match update.install(&file) {
        Ok(()) => Ok(()),
        Err(e) => Err((update, file, e)),
    })
    .await;
    match result {
        Ok(Ok(())) => {
            app.request_restart();
            Ok(())
        }
        Ok(Err((update, file, e))) => {
            takeworks_video::diagnostic!("update: not installed ({e})");
            *stage() = Stage::Ready { update, file };
            Err("The update could not be installed. TakeWorks stays on this version")
        }
        Err(e) => {
            takeworks_video::diagnostic!("update: not installed ({e})");
            *stage() = Stage::Idle;
            Err("The update could not be installed. TakeWorks stays on this version")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_never_passes_one_hundred() {
        assert_eq!(percent(50, Some(200)), 25);
        assert_eq!(percent(300, Some(200)), 100);
        assert_eq!((percent(300, None), percent(300, Some(0))), (0, 0));
    }

    #[test]
    fn a_failed_check_can_be_tried_again() {
        assert!(!Stage::Failed("x").is_busy() && !Stage::UpToDate.is_busy());
        assert!(Stage::Downloading { version: "0.2.0".into(), percent: 3 }.is_busy());
    }
}
