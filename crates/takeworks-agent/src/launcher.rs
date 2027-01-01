//! The one program an agent may start: `tw`, in the folder it works in.
//!
//! It is a copy of `takeworks-helper`, which leaves a request in that folder. The app does the work
//! outside the sandbox. The program itself has to be in the folder: the sandbox of `agy` does not start
//! programs from anywhere else, and then `agy` may try the same command again without a sandbox.

use std::{fs, io, io::Write, path::Path};

use serde_json::{Value, json};

/// Scripts that did this before. An agent that remembers them has to start over.
const OLD_SCRIPTS: [&str; 4] = ["chup.py", "tw.py", "cong_cu.py", "photo.cmd"];
/// The program in the folder.
const PROGRAM: &str = if cfg!(windows) { "tw.exe" } else { "tw" };

/// Which shell an agent types its commands into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shell {
    /// Also on Windows: Claude Code brings its own.
    Unix,
    /// `cmd.exe` or PowerShell.
    Windows,
}

impl Shell {
    /// The shell that `agent` uses on this computer.
    pub fn of(agent: &str) -> Self {
        // the app itself starts the program for an agent with an API key, so no shell is involved
        if cfg!(windows) && !matches!(agent, "claude" | "api" | "byok") { Self::Windows } else { Self::Unix }
    }

    /// How the agent starts the program.
    pub fn command(self) -> &'static str {
        match self {
            Self::Unix => "./tw",
            Self::Windows => r".\tw.exe",
        }
    }

    /// What `agy` may do without asking, as its `--settings`. Nobody answers its questions, so asking means no.
    ///
    /// It may run any command inside its sandbox, which holds no other files of the user and no network, and
    /// none outside. A rule for a command would also let that command run outside: with one for `cat` it could
    /// read every file. Windows gets rules for the app's own program only, because an older Windows has no
    /// sandbox. Each has to match the whole command. The input of a tool only comes from a file there: JSON in
    /// the command could carry a second command along.
    pub fn agy_settings(self) -> Value {
        match self {
            Self::Unix => json!({"toolPermission": "proceed-in-sandbox"}),
            Self::Windows => {
                let own = [
                    "photo [0-9][0-9., ]*",
                    "wait",
                    r"run [a-z_]+( [a-z]+\.json)?",
                    r"call [\w-]+ [\w-]+( [a-z]+\.json)?",
                ]
                .map(|rest| format!(r"command(regex:^(\.\\)?tw\.exe {rest}$)"));
                json!({"toolPermission": "proceed-in-sandbox", "permissions": {"allow": own}})
            }
        }
    }
}

/// How `agent` starts the program. Claude Code has no sandbox, so it gets the one that it cannot
/// overwrite, unless a shell would cut its path in two.
pub fn helper_command(agent: &str, helper: &Path) -> String {
    let path = helper.to_string_lossy();
    let is_plain = path.starts_with('/') && path.chars().all(|c| c.is_alphanumeric() || "/._-".contains(c));
    if agent == "claude" && is_plain { path.into_owned() } else { Shell::of(agent).command().to_owned() }
}

/// Puts the program into `folder`. Returns whether scripts of an older version were there; they are removed.
pub fn place_helper(folder: &Path, helper: &Path) -> io::Result<bool> {
    let program = fs::read(helper).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => io::Error::new(e.kind(), "A part of TakeWorks is missing. Install TakeWorks again"),
        _ => e,
    })?;
    let place = folder.join(PROGRAM);
    // Windows cannot replace a program that runs, so the right one stays. An agent may have changed it.
    if fs::read(&place).ok().as_ref() != Some(&program) {
        // never written in place: macOS ends a program whose file changes while it runs
        let mut new = tempfile::Builder::new().prefix(".tw-").tempfile_in(folder)?;
        new.write_all(&program)?;
        #[cfg(unix)]
        new.as_file().set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        new.persist(&place).map_err(|e| e.error)?;
    }
    let mut had_old = false;
    for name in OLD_SCRIPTS {
        match fs::remove_file(folder.join(name)) {
            Ok(()) => had_old = true,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(had_old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_lies_in_the_folder() {
        let folder = tempfile::tempdir().unwrap();
        let helper = folder.path().join("helper");
        assert!(place_helper(folder.path(), &helper).is_err() && !folder.path().join(PROGRAM).exists());
        fs::write(&helper, "#!/bin/sh\nprintf '%s|' \"$0\" \"$@\"\n").unwrap();
        fs::write(folder.path().join("chup.py"), "").unwrap();
        assert!(place_helper(folder.path(), &helper).unwrap());
        assert!(!place_helper(folder.path(), &helper).unwrap() && !folder.path().join("chup.py").exists());
        fs::write(folder.path().join(PROGRAM), "changed by an agent").unwrap();
        place_helper(folder.path(), &helper).unwrap();
        assert_eq!(fs::read(folder.path().join(PROGRAM)).unwrap(), fs::read(&helper).unwrap());
        #[cfg(unix)]
        {
            let mut run = std::process::Command::new("./tw");
            let output = run.args(["run", "ask"]).current_dir(folder.path()).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&output.stdout), "./tw|run|ask|");
        }
    }

    #[cfg(unix)]
    #[test]
    fn claude_gets_the_program_it_cannot_change() {
        let shipped = Path::new("/Applications/TakeWorks.app/Contents/Resources/app/tools/takeworks-helper");
        assert_eq!(helper_command("claude", shipped), shipped.to_string_lossy());
        assert_eq!(helper_command("claude", Path::new("/My Apps/takeworks-helper")), "./tw");
        assert_eq!(helper_command("agy", shipped), "./tw");
    }

    #[test]
    fn windows_rules_let_no_second_command_through() {
        let settings = Shell::Windows.agy_settings();
        let rules: Vec<regex::Regex> = settings["permissions"]["allow"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|rule| {
                regex::Regex::new(rule.as_str()?.strip_prefix("command(regex:")?.strip_suffix(')')?).ok()
            })
            .collect();
        assert_eq!(rules.len(), 4);
        let allowed = |command: &str| rules.iter().any(|rule| rule.is_match(command));
        for command in [
            r".\tw.exe photo 1.2, 3",
            "tw.exe wait",
            r".\tw.exe run save_script args.json",
            r"tw.exe call my-maps find_place args.json",
            "tw.exe run status",
        ] {
            assert!(allowed(command), "{command}");
        }
        for command in [
            "tw.exe photo 1 & del x",
            "tw.exe wait && calc",
            r#"tw.exe run ask {"a":1}"#,
            r"tw.exe run ask ..\x.json",
            "tw.exe run ask args.json | more",
            "xtw.exe wait",
        ] {
            assert!(!allowed(command), "{command}");
        }
    }

    #[test]
    fn no_command_may_leave_the_sandbox_on_a_mac() {
        // an allow rule also holds outside the sandbox
        assert_eq!(Shell::Unix.agy_settings(), json!({"toolPermission": "proceed-in-sandbox"}));
    }
}
