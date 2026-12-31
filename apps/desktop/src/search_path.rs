//! Where the programs the app starts are found.
use std::path::Path;
#[cfg(unix)]
use std::{process::Stdio, time::Duration};

#[cfg(unix)]
use tokio::process::Command;

/// Folders where commands are found.
pub fn folders() -> String {
    std::env::var("PATH").unwrap_or_default()
}

/// An app opened from Finder only sees a few basic command folders. Take over the ones from the user's
/// shell, so everything started from here finds codex, claude, agy and ffmpeg.
///
/// Call this first in `main`, while there is only one thread.
#[allow(unsafe_code, reason = "runs before any other thread starts")]
pub fn adopt(tools: &Path) {
    #[cfg(unix)]
    let found =
        tokio::runtime::Builder::new_current_thread().enable_all().build().expect("tokio").block_on(ask_shell());
    #[cfg(not(unix))]
    let found = std::env::var("PATH").unwrap_or_default();
    // the shipped versions come first, because they are the ones that were tested
    let shipped = tools.is_dir().then(|| tools.to_path_buf());
    let known: Vec<_> = std::env::split_paths(&found).collect();
    let installed = installer_folders().into_iter().filter(|folder| !known.contains(folder)).collect::<Vec<_>>();
    let all = std::env::join_paths(shipped.into_iter().chain(known).chain(installed));
    let found = all.map(|x| x.to_string_lossy().into_owned()).unwrap_or(found);
    // SAFETY: the short runtime above is gone, so no other thread can be reading the environment
    unsafe { std::env::set_var("PATH", found) };
}

/// Where the agents' installers put their programs. The system only learns about them at the next sign-in, or when
/// the shell reads its settings again, and one of them may be installed from here.
fn installer_folders() -> Vec<std::path::PathBuf> {
    let home = crate::system::home().join(".local").join("bin");
    let inside = |variable: &str, folder: &str| std::env::var_os(variable).map(|x| Path::new(&x).join(folder));
    let on_windows = [
        inside("LOCALAPPDATA", r"agy\bin"),
        inside("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"),
        inside("APPDATA", "npm"),
    ];
    std::iter::once(home).chain(on_windows.into_iter().flatten().filter(|_| cfg!(windows))).collect()
}

#[cfg(unix)]
async fn ask_shell() -> String {
    let existing = std::env::var("PATH").unwrap_or_default();
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let query = Command::new(shell)
        .args(["-lic", "printf '\\n@@%s@@\\n' \"$PATH\""])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = match tokio::time::timeout(Duration::from_secs(8), query).await {
        Ok(Ok(o)) => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => String::new(),
    };
    let home = std::env::var("HOME").unwrap_or_default();
    let shell_path = output.split("@@").nth(1).unwrap_or("").to_owned();
    let mut found: Vec<String> = Vec::new();
    for p in shell_path.split(':').chain(existing.split(':')).map(str::to_owned).chain([
        format!("{home}/.local/bin"),
        "/opt/homebrew/bin".into(),
        "/usr/local/bin".into(),
    ]) {
        if !p.is_empty() && !found.contains(&p) {
            found.push(p);
        }
    }
    found.join(":")
}
