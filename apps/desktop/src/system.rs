//! The few things every operating system does its own way: opening links, small dialogs, free disk space and
//! stopping a program together with everything it started.
use std::path::{Path, PathBuf};

/// The user's home folder.
pub fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// Opens a web address in the user's browser. The caller has checked that it is one.
pub fn open_link(address: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(address).spawn();
    // not through `cmd /c start`, which would read `&` in an address as a second command
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", address]).spawn();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = std::process::Command::new("xdg-open").arg(address).spawn();
}

/// Shows a folder in Finder or Explorer, and makes it first when it is not there yet.
pub fn open_folder(folder: &Path) {
    let _ = std::fs::create_dir_all(folder);
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(folder).spawn();
}

/// Asks whether to quit although a video is still being made.
pub async fn quit_anyway() -> bool {
    #[cfg(target_os = "macos")]
    {
        let question = "display dialog \"A video is still being made. If you quit now, it stops and you can continue it later.\" with title \"TakeWorks\" buttons {\"Quit anyway\", \"Keep working\"} default button 2 cancel button 2 with icon caution";
        let answer = tokio::process::Command::new("osascript").args(["-e", question]).output().await;
        answer.is_ok_and(|o| o.status.success())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let answer = rfd::AsyncMessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title("TakeWorks")
            .set_description(
                "A video is still being made. If you quit now, it stops and you can continue it later.\n\nQuit anyway?",
            )
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        answer.await == rfd::MessageDialogResult::Yes
    }
}

/// Says why the app cannot start.
pub fn alert(reason: &str) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("osascript")
        .args(["-e", "on run a", "-e", "display alert \"TakeWorks\" message (item 1 of a)", "-e", "end run", reason])
        .status();
    #[cfg(not(target_os = "macos"))]
    let _ = rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("TakeWorks")
        .set_description(reason)
        .show();
}

/// Free space on the disk that holds a folder.
#[cfg(unix)]
#[allow(unsafe_code, reason = "the standard library cannot read free disk space")]
pub fn free_bytes(folder: &Path) -> Option<u64> {
    let path = std::ffi::CString::new(folder.to_str()?).ok()?;
    let mut info = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `path` ends with a zero byte, and `info` is only read after the call says it filled it
    let info = unsafe { (libc::statvfs(path.as_ptr(), info.as_mut_ptr()) == 0).then(|| info.assume_init()) }?;
    Some(u64::from(info.f_bavail) * info.f_frsize)
}

/// Free space on the disk that holds a folder.
#[cfg(windows)]
#[allow(unsafe_code, reason = "the standard library cannot read free disk space")]
pub fn free_bytes(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    let path: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: `path` ends with a zero, `free` outlives the call, and the other two results may be null
    let done = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (done != 0).then_some(free)
}

/// Waits until somebody asks this program to stop.
pub async fn asked_to_stop() {
    #[cfg(unix)]
    {
        let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("signal");
        tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = terminate.recv() => {} }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
}

/// Opens a file or a folder with the program the user normally opens it with.
pub fn open_file(path: &Path) {
    #[cfg(windows)]
    let _ = std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(path).spawn();
    #[cfg(not(windows))]
    let _ = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(path).spawn();
}

/// Shows a file in Finder or Explorer, selected.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own kind of quotes
        let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    open_folder(path.parent().unwrap_or(path));
}

/// Moves a folder to the Trash or the Recycle Bin. Says whether it is gone.
pub fn to_trash(folder: &Path) -> bool {
    #[cfg(not(windows))]
    let _ = std::process::Command::new("/usr/bin/trash").arg(folder).output();
    #[cfg(windows)]
    {
        const SCRIPT: &str = "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteDirectory($env:TAKEWORKS_TRASH, 'OnlyErrorDialogs', 'SendToRecycleBin')";
        let mut command = std::process::Command::new("powershell");
        command.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).env("TAKEWORKS_TRASH", folder);
        std::os::windows::process::CommandExt::creation_flags(&mut command, takeworks_agent::NO_WINDOW);
        let _ = command.output();
    }
    !folder.exists()
}

#[cfg(test)]
mod tests {
    #[test]
    fn knows_the_disk_and_the_home_folder() {
        assert!(super::home().is_dir());
        assert!(super::free_bytes(&super::home()).is_some_and(|n| n > 0));
    }
}
