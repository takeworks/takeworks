//! The one place that knows yt-dlp, a separate program that reads videos on YouTube and other sites.
//!
//! The app fetches it when it is first needed and keeps it in its own folder. A yt-dlp that the user
//! installed is neither used nor changed.

mod install;

use std::{ffi::OsString, path::PathBuf, sync::LazyLock, time::Duration};

use regex::Regex;
use tokio::sync::{Mutex, MutexGuard, watch};

use crate::{
    Error, Result, Steps,
    program::{self, Finished},
};
use install::Install;

/// Failures that a newer version would not fix: the video itself, the place, or the network.
static NOT_ITS_FAULT: LazyLock<Regex> = LazyLock::new(|| {
    let video = "private video|members-only|has been removed|account.{0,40}terminated|premieres in|is offline";
    let place = "available in your (?:country|location)|unsupported url";
    let network = "getaddrinfo|failed to resolve|network is unreachable|connection refused|certificate verify";
    Regex::new(&format!("(?i){video}|{place}|{network}")).unwrap()
});

/// Reads videos on the web.
#[derive(Debug)]
pub struct YtDlp {
    install: Install,
    /// Held while the program is fetched or replaced.
    turn: Mutex<()>,
    /// The last line of the job that is fetching it, for the jobs that wait.
    progress: watch::Sender<Option<String>>,
}

impl YtDlp {
    /// Keeps the program in `folder`.
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self::with(Install::new(folder.into()))
    }

    fn with(install: Install) -> Self {
        Self { install, turn: Mutex::new(()), progress: watch::Sender::new(None) }
    }

    /// Waits until no other job is fetching the program. Until then this job shows the other's progress.
    async fn turn(&self, steps: &Steps) -> MutexGuard<'_, ()> {
        let mut progress = self.progress.subscribe();
        progress.mark_changed();
        let turn = self.turn.lock();
        tokio::pin!(turn);
        loop {
            tokio::select! {
                biased;
                turn = &mut turn => {
                    // what a stopped job said last is no longer true
                    self.progress.send_replace(None);
                    return turn;
                }
                Ok(()) = progress.changed() => {
                    let line = progress.borrow_and_update().clone();
                    if let Some(line) = line {
                        steps.say(line);
                    }
                }
            }
        }
    }

    /// Steps that the waiting jobs see too.
    fn shared(&self, steps: &Steps) -> Steps {
        let (steps, progress) = (steps.clone(), self.progress.clone());
        Steps::new(move |line| {
            progress.send_replace(Some(line.clone()));
            steps.say(line);
        })
    }

    /// Runs the program for one address. When it fails in a way that a newer version may fix, looks
    /// for one, at most once a day, and tries again.
    pub(crate) async fn run(
        &self,
        steps: &Steps,
        arguments: &[OsString],
        address: &str,
        patience: Duration,
    ) -> Result<Finished> {
        if !(address.starts_with("https://") || address.starts_with("http://")) {
            return Err(Error::ForbiddenAddress);
        }
        let program = self.program(steps).await?;
        let first = self.start(program.clone(), arguments, address, patience).await?;
        if first.succeeded || NOT_ITS_FAULT.is_match(&first.errors) {
            return Ok(first);
        }
        takeworks_video::diagnostic!("yt-dlp failed: {}", without_addresses(&first.errors));
        match self.newer(steps, program).await {
            Some(program) => self.start(program, arguments, address, patience).await,
            None => Ok(first),
        }
    }

    async fn start(
        &self,
        program: PathBuf,
        arguments: &[OsString],
        address: &str,
        patience: Duration,
    ) -> Result<Finished> {
        // no settings, plugins or cookies of the user, and nothing written outside the app's folder
        let mut all: Vec<OsString> =
            ["--ignore-config", "--no-plugin-dirs", "--no-playlist", "--no-warnings", "--cache-dir"]
                .map(OsString::from)
                .into();
        all.push(self.install.cache().into());
        all.extend_from_slice(arguments);
        all.extend(["--".into(), address.into()]);
        program::run(program, all, patience).await
    }

    /// The program, fetched first when it is not there yet.
    async fn program(&self, steps: &Steps) -> Result<PathBuf> {
        let _turn = self.turn(steps).await;
        if let Some(program) = self.install.current() {
            return Ok(program);
        }
        self.install.fetch_latest(&self.shared(steps)).await
    }

    /// A newer program than `failed`, if there is one. Not being able to look is not an error: the
    /// first failure is the one to report.
    async fn newer(&self, steps: &Steps, failed: PathBuf) -> Option<PathBuf> {
        let _turn = self.turn(steps).await;
        // another video may have fetched it in the meantime
        if let Some(program) = self.install.current().filter(|program| *program != failed) {
            return Some(program);
        }
        match self.install.update(&self.shared(steps)).await {
            Ok(program) => program,
            Err(e) => {
                takeworks_video::diagnostic!("could not update yt-dlp: {e}");
                None
            }
        }
    }
}

/// The end of what a program printed. Addresses can hold signatures.
fn without_addresses(text: &str) -> String {
    static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").unwrap());
    takeworks_programs::last_words(&ADDRESS.replace_all(text, "(address)"))
}

#[cfg(all(test, unix))]
pub(crate) mod tests {
    use std::{
        fs,
        io::{Cursor, Write},
        os::unix::fs::PermissionsExt,
        path::Path,
        sync::{Arc, Mutex as Shared},
    };

    use sha2::{Digest, Sha256};

    use super::*;
    use crate::program::tests::serve;

    /// A yt-dlp whose place is taken by a small script.
    pub(crate) fn fake(folder: &Path, script: &str) -> YtDlp {
        put(folder, "2026.01.01", script);
        YtDlp::with(Install::from(folder.into(), "http://127.0.0.1:1".into()))
    }

    fn put(folder: &Path, version: &str, script: &str) {
        let program = folder.join(version).join(install::PROGRAM);
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(folder.join("current.json"), format!(r#"{{"version": "{version}", "looked": 0}}"#)).unwrap();
    }

    /// A release file holding a script that answers like yt-dlp.
    fn release(version: &str) -> Vec<u8> {
        let script = format!("#!/bin/sh\n[ \"$1\" = --version ] && echo {version} && exit\necho \"{version} $*\"\n");
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [(install::PROGRAM, script.as_str()), ("_internal/part", "x")] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn sums(file: &[u8]) -> Vec<u8> {
        format!("{}  other.zip\n{:x}  {}\n", "0".repeat(64), Sha256::digest(file), install::ASSET).into_bytes()
    }

    /// Release pages with one good version, one whose file was changed, and one that does not start.
    async fn releases(latest: &'static str) -> String {
        serve(|path| {
            let version = ["2026.02.02", "2026.03.03", "2026.04.04"].into_iter().find(|v| path.contains(v));
            match version {
                Some(_) if path.contains("/tag/") => (200, "text/html", Vec::new()),
                Some("2026.04.04") if path.ends_with("sums") => (200, "text/plain", sums(&release("9999.99.99"))),
                Some("2026.04.04") => (200, "application/zip", release("9999.99.99")),
                Some(version) if path.ends_with("sums") => (200, "text/plain", sums(&release(version))),
                Some("2026.03.03") => (200, "application/zip", b"something else".to_vec()),
                Some(version) => (200, "application/zip", release(version)),
                None if path.starts_with("/good") => (302, "location: /tag/2026.02.02", Vec::new()),
                None if path.starts_with("/changed") => (302, "location: /tag/2026.03.03", Vec::new()),
                None => (302, "location: /tag/2026.04.04", Vec::new()),
            }
        })
        .await
            + latest
    }

    fn from(folder: &Path, server: String) -> YtDlp {
        YtDlp::with(Install::from(folder.into(), server))
    }

    async fn ask(reader: &YtDlp, steps: &Steps) -> Result<Finished> {
        reader.run(steps, &["-J".into()], "https://example.com/v", Duration::from_secs(20)).await
    }

    fn left_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(folder).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[tokio::test]
    async fn fetches_it_once_and_runs_it_apart_from_the_users_settings() {
        let folder = tempfile::tempdir().unwrap();
        let reader = from(folder.path(), releases("good").await);
        let said = Arc::new(Shared::new(Vec::new()));
        let heard = said.clone();
        let steps = Steps::new(move |line| heard.lock().unwrap().push(line));
        let answer = String::from_utf8(ask(&reader, &steps).await.unwrap().output).unwrap();
        assert!(answer.starts_with("2026.02.02 --ignore-config --no-plugin-dirs --no-playlist"), "{answer}");
        assert!(answer.ends_with("-J -- https://example.com/v\n"), "{answer}");
        assert!(said.lock().unwrap()[0].starts_with("Getting the video reader"));
        assert_eq!(left_in(folder.path()), ["2026.02.02", "current.json"]);
        let count = said.lock().unwrap().len();
        ask(&reader, &steps).await.unwrap();
        assert_eq!(said.lock().unwrap().len(), count, "it is fetched only once");
    }

    #[tokio::test]
    async fn a_job_that_waits_shows_the_same_progress() {
        let folder = tempfile::tempdir().unwrap();
        let reader = from(folder.path(), releases("good").await);
        let listen = || {
            let said = Arc::new(Shared::new(Vec::new()));
            let heard = said.clone();
            (said, Steps::new(move |line| heard.lock().unwrap().push(line)))
        };
        let ((first, one), (second, two)) = (listen(), listen());
        let (a, b) = tokio::join!(ask(&reader, &one), ask(&reader, &two));
        assert!(a.unwrap().succeeded && b.unwrap().succeeded);
        let ends = |said: &Shared<Vec<String>>| {
            let said = said.lock().unwrap();
            (said[0].clone(), said[said.len() - 1].clone())
        };
        assert_eq!(ends(&first), ends(&second));
        assert_eq!(left_in(folder.path()), ["2026.02.02", "current.json"], "fetched once");

        // later jobs hear nothing of it
        let (third, three) = listen();
        ask(&reader, &three).await.unwrap();
        assert!(third.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_file_that_was_changed_or_does_not_start_is_thrown_away() {
        for (server, is_expected) in [
            ("changed", (|e| matches!(e, Error::ReaderNotGenuine)) as fn(&Error) -> bool),
            ("broken", |e| matches!(e, Error::ReaderBroken(_))),
        ] {
            let folder = tempfile::tempdir().unwrap();
            let failed = ask(&from(folder.path(), releases(server).await), &Steps::silent()).await.unwrap_err();
            assert!(is_expected(&failed), "{failed:?}");
            assert!(left_in(folder.path()).is_empty());
        }
    }

    #[tokio::test]
    async fn a_failure_looks_for_a_newer_version_once_a_day() {
        let folder = tempfile::tempdir().unwrap();
        put(folder.path(), "2026.01.01", "echo 'ERROR: cannot parse data' >&2; exit 1");
        let reader = from(folder.path(), releases("good").await);
        let answer = ask(&reader, &Steps::silent()).await.unwrap();
        assert!(answer.succeeded && answer.output.starts_with(b"2026.02.02"));

        // the newest one fails too, but it was looked for a moment ago
        let program = folder.path().join("2026.02.02").join(install::PROGRAM);
        fs::write(&program, "#!/bin/sh\necho 'ERROR: cannot parse data' >&2; exit 1").unwrap();
        let elsewhere = from(folder.path(), "http://127.0.0.1:1".into());
        assert!(!ask(&elsewhere, &Steps::silent()).await.unwrap().succeeded);
    }

    #[tokio::test]
    async fn a_bad_update_keeps_the_older_program() {
        for server in ["changed", "broken"] {
            let folder = tempfile::tempdir().unwrap();
            put(folder.path(), "2026.01.01", "echo 'ERROR: cannot parse data' >&2; exit 1");
            let reader = from(folder.path(), releases(server).await);
            assert!(!ask(&reader, &Steps::silent()).await.unwrap().succeeded);
            assert_eq!(left_in(folder.path()), ["2026.01.01", "current.json"]);
            assert!(reader.install.current().unwrap().starts_with(folder.path().join("2026.01.01")));
        }
    }

    #[tokio::test]
    async fn a_private_video_is_no_reason_to_update() {
        let folder = tempfile::tempdir().unwrap();
        put(folder.path(), "2026.01.01", "echo 'ERROR: Private video. Sign in' >&2; exit 1");
        let reader = from(folder.path(), releases("good").await);
        assert!(!ask(&reader, &Steps::silent()).await.unwrap().succeeded);
        assert_eq!(left_in(folder.path()), ["2026.01.01", "current.json"]);
    }

    #[tokio::test]
    async fn stopping_a_download_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        // sends the start of the file and then nothing more
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let mut open = Vec::new();
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = [0; 2048];
                let size = stream.read(&mut request).await.unwrap();
                let request = String::from_utf8_lossy(&request[..size]).to_lowercase();
                let answer = if request.contains("/latest") {
                    "HTTP/1.1 302 x\r\nlocation: /tag/2026.02.02\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                        .into()
                } else if request.contains("sums") {
                    let sums = String::from_utf8(sums(b"")).unwrap();
                    format!("HTTP/1.1 200 x\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{sums}", sums.len())
                } else if request.contains("/tag/") {
                    "HTTP/1.1 200 x\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".into()
                } else {
                    "HTTP/1.1 200 x\r\ncontent-length: 5000000\r\n\r\nstart".to_owned()
                };
                stream.write_all(answer.as_bytes()).await.unwrap();
                open.push(stream);
            }
        });
        let (reader, folder) = (from(folder.path(), server), folder);
        let stopped = tokio::time::timeout(Duration::from_millis(700), ask(&reader, &Steps::silent())).await;
        assert!(stopped.is_err());
        assert!(left_in(folder.path()).is_empty(), "{:?}", left_in(folder.path()));
    }

    #[tokio::test]
    async fn only_web_addresses_reach_the_program() {
        let folder = tempfile::tempdir().unwrap();
        let reader = fake(folder.path(), "echo ran");
        for address in ["--exec=ls", "file:///etc/hosts", "ytsearch:cats"] {
            let answer = reader.run(&Steps::silent(), &[], address, Duration::from_secs(5)).await;
            assert!(matches!(answer, Err(Error::ForbiddenAddress)));
        }
    }
}
