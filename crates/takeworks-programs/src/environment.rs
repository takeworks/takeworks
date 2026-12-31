//! What other programs get to see of the environment.

use std::ffi::OsString;

/// The variables a program needs to work. Everything else stays here, so a key that is added one day
/// does not leak.
pub(crate) fn needed() -> impl Iterator<Item = (OsString, OsString)> {
    std::env::vars_os().filter(|(name, _)| is_needed(&name.to_string_lossy()))
}

fn is_needed(name: &str) -> bool {
    const EVERYWHERE: [&str; 13] = [
        "PATH",
        "HOME",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "LANG",
        "LANGUAGE",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    const ON_WINDOWS: [&str; 20] = [
        "SYSTEMROOT",
        "SYSTEMDRIVE",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "TEMP",
        "TMP",
        "USERNAME",
        "USERPROFILE",
        "HOMEDRIVE",
        "HOMEPATH",
        "APPDATA",
        "LOCALAPPDATA",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "PROGRAMW6432",
        "COMMONPROGRAMFILES",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
    ];
    // Windows and the proxy settings do not care about upper and lower case
    let name = name.to_ascii_uppercase();
    EVERYWHERE.contains(&name.as_str())
        || name.starts_with("LC_")
        || (cfg!(windows) && ON_WINDOWS.contains(&name.as_str()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn keys_stay_here() {
        for name in ["PATH", "HOME", "LC_ALL", "https_proxy", "NO_PROXY"] {
            assert!(super::is_needed(name), "{name}");
        }
        for name in ["ELEVENLABS_API_KEY", "ANTHROPIC_API_KEY", "GITHUB_TOKEN", "TAKEWORKS_DATA", "PYTHONPATH", ""] {
            assert!(!super::is_needed(name), "{name}");
        }
        assert_eq!(super::is_needed("LocalAppData"), cfg!(windows));
    }
}
