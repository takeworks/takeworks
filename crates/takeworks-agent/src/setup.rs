//! Installs an agent with its maker's own installer and signs the user in, without a terminal.
//!
//! The installers write into the user's own folders only and check what they download. The sign-in opens
//! the browser. Some agents then show a code there, which [`Setup::enter_code`] hands over.

use std::{
    collections::HashMap,
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use takeworks_programs::Group;
use takeworks_settings::AgentId;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::Command,
    sync::mpsc,
    task::AbortHandle,
    time::timeout,
};

use crate::process::find;

const INSTALL_PATIENCE: Duration = Duration::from_secs(20 * 60);
/// People look for passwords and phones while signing in.
const SIGN_IN_PATIENCE: Duration = Duration::from_secs(10 * 60);
const MAX_INSTALLER_BYTES: usize = 1 << 20;
/// How much of what a program printed is kept.
const MAX_PRINTED: usize = 16_000;
const MAX_CODE: usize = 4000;

/// What to do for an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Work {
    /// Install it, then sign in.
    Install,
    /// Only sign in.
    SignIn,
}

/// How far the work is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Still busy.
    Running,
    /// The agent can work now.
    Done,
    /// See [`Progress::line`].
    Failed,
}

/// What the app shows about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Progress {
    /// What is happening now: installing turns into signing in.
    pub work: Work,
    /// How far it is.
    pub state: State,
    /// The last line the program printed, or why it failed.
    pub line: String,
    /// The page to sign in at, for when the browser did not open.
    pub address: Option<String>,
}

/// Why something could not be started, in words for the user.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    /// There is no program behind it.
    #[error("This agent needs a key, not an installation")]
    NoProgram,
    /// Nothing waits for a code.
    #[error("Nothing is waiting for a code. Start signing in again")]
    NotWaiting,
    /// It is empty, too long or has more than one line.
    #[error("That does not look like a sign-in code")]
    BadCode,
}

/// Why it ended early.
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("The installer could not be downloaded. Check the internet connection and try again")]
    Download,
    #[error("It took too long. Try again")]
    TooSlow,
    #[error("It stopped early: {0}")]
    Ended(String),
    #[error("It was installed, but the app cannot find it. Open TakeWorks again")]
    NotFound,
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug)]
struct Job {
    progress: Progress,
    code: mpsc::UnboundedSender<String>,
    task: Option<AbortHandle>,
}

type Jobs = Arc<Mutex<HashMap<AgentId, Job>>>;

/// The installations and sign-ins of this run of the app.
#[derive(Debug, Clone)]
pub struct Setup {
    search_path: String,
    web: reqwest::Client,
    jobs: Jobs,
}

impl Setup {
    /// `search_path` is where programs are looked for, also those installed later.
    pub fn new(search_path: String, web: reqwest::Client) -> Self {
        Self { search_path, web, jobs: Jobs::default() }
    }

    /// The latest work for each agent.
    pub fn progress(&self) -> HashMap<AgentId, Progress> {
        self.jobs().iter().map(|(agent, job)| (*agent, job.progress.clone())).collect()
    }

    /// Starts in the background. Nothing changes when this agent is already being set up.
    pub fn start(&self, agent: AgentId, work: Work) -> Result<(), SetupError> {
        if agent.is_api() || work == Work::Install && matches!(agent, AgentId::Grok | AgentId::Cursor) {
            return Err(SetupError::NoProgram);
        }
        let mut jobs = self.jobs();
        if jobs.get(&agent).is_some_and(|job| job.progress.state == State::Running) {
            return Ok(());
        }
        let (code, codes) = mpsc::unbounded_channel();
        let progress = Progress { work, state: State::Running, line: String::new(), address: None };
        jobs.insert(agent, Job { progress, code, task: None });
        let this = self.clone();
        let task = tokio::spawn(async move {
            let result = this.run(agent, work, codes).await;
            this.change(agent, |progress| {
                progress.address = None;
                match result {
                    Ok(()) => progress.state = State::Done,
                    Err(e) => (progress.state, progress.line) = (State::Failed, e.to_string()),
                }
            });
        });
        if let Some(job) = jobs.get_mut(&agent) {
            job.task = Some(task.abort_handle());
        }
        Ok(())
    }

    /// Stops the work for an agent, with every program it started.
    pub fn stop(&self, agent: AgentId) {
        if let Some(task) = self.jobs().remove(&agent).and_then(|job| job.task) {
            task.abort();
        }
    }

    /// Stops everything.
    pub fn close(&self) {
        AgentId::ALL.into_iter().for_each(|agent| self.stop(agent));
    }

    /// Hands over the code that the browser showed after signing in.
    pub fn enter_code(&self, agent: AgentId, code: &str) -> Result<(), SetupError> {
        let code = code.trim();
        if code.is_empty() || code.len() > MAX_CODE || code.chars().any(char::is_control) {
            return Err(SetupError::BadCode);
        }
        let jobs = self.jobs();
        let job = jobs.get(&agent).filter(|job| {
            job.progress.state == State::Running && job.progress.work == Work::SignIn && !job.code.is_closed()
        });
        job.ok_or(SetupError::NotWaiting)?.code.send(code.to_owned()).map_err(|_| SetupError::NotWaiting)
    }

    fn jobs(&self) -> MutexGuard<'_, HashMap<AgentId, Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, agent: AgentId, change: impl FnOnce(&mut Progress)) {
        if let Some(job) = self.jobs().get_mut(&agent) {
            change(&mut job.progress);
        }
    }

    async fn run(&self, agent: AgentId, work: Work, codes: mpsc::UnboundedReceiver<String>) -> Result<(), Failure> {
        if work == Work::Install {
            self.install(agent).await?;
            self.change(agent, |progress| (progress.work, progress.line) = (Work::SignIn, String::new()));
        }
        let program = find(agent.program(), &self.search_path).ok_or(Failure::NotFound)?;
        let mut command = self.command(program);
        command.args(sign_in(agent));
        self.follow(agent, command, codes, SIGN_IN_PATIENCE).await
    }

    async fn install(&self, agent: AgentId) -> Result<(), Failure> {
        let script = self.download(installer(agent)).await.ok_or(Failure::Download)?;
        let folder = tempfile::tempdir()?;
        let file = folder.path().join(if cfg!(windows) { "install.ps1" } else { "install.sh" });
        tokio::fs::write(&file, script).await?;
        let mut command = if cfg!(windows) {
            let mut command = self.command("powershell");
            command.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"]);
            command
        } else {
            self.command("/bin/bash")
        };
        command.arg(&file).env("CODEX_NON_INTERACTIVE", "1");
        self.follow(agent, command, mpsc::unbounded_channel().1, INSTALL_PATIENCE).await
    }

    /// An installer. `None` when it did not arrive, or something else did, such as the page of a hotel's network.
    async fn download(&self, address: &str) -> Option<Vec<u8>> {
        let answer = self.web.get(address).timeout(Duration::from_secs(60)).send().await.ok()?;
        let answer = answer.error_for_status().ok().filter(|answer| answer.url().scheme() == "https")?;
        let is_page =
            answer.headers().get("content-type").is_some_and(|kind| kind.as_bytes().starts_with(b"text/html"));
        let script = answer.bytes().await.ok()?;
        let is_script = !is_page && !script.trim_ascii_start().starts_with(b"<") && !script.is_empty();
        (is_script && script.len() <= MAX_INSTALLER_BYTES).then(|| script.to_vec())
    }

    /// Sees only what it needs of the environment, so no key of the user reaches it.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::from(takeworks_programs::command(program));
        command.env("PATH", &self.search_path).current_dir(std::env::temp_dir());
        command
    }

    /// Runs a program to its end, showing what it prints. Dropping this stops the program and what it started.
    async fn follow(
        &self,
        agent: AgentId,
        mut command: Command,
        mut codes: mpsc::UnboundedReceiver<String>,
        patience: Duration,
    ) -> Result<(), Failure> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let group = Group::new(child.id());
        let (input, output, errors) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let printed = Mutex::new(String::new());
        let hear = |text: &str| {
            let mut printed = printed.lock().unwrap_or_else(PoisonError::into_inner);
            printed.push_str(text);
            if printed.len() > MAX_PRINTED {
                let first = printed.len() - MAX_PRINTED;
                let start = (first..).find(|at| printed.is_char_boundary(*at)).unwrap_or(first);
                printed.drain(..start);
            }
            let (line, address) = (last_line(&printed), address(&printed));
            self.change(agent, |progress| {
                progress.line = line;
                progress.address = address.or(progress.address.take());
            });
        };
        let hand_over = async {
            let mut input = input;
            while let Some(code) = codes.recv().await {
                if let Some(input) = &mut input {
                    hear("\n"); // a terminal would show the Enter key too
                    // when it no longer reads, its end says why
                    let _ = input.write_all(format!("{code}\n").as_bytes()).await;
                    let _ = input.flush().await;
                }
            }
            // the input stays open: some programs take its end for "cancel"
            std::future::pending::<()>().await;
        };
        let ended = async {
            let ((), (), status) = tokio::join!(listen(output, &hear), listen(errors, &hear), child.wait());
            status
        };
        let status = tokio::select! {
            status = timeout(patience, ended) => status.map_err(|_| Failure::TooSlow)??,
            () = hand_over => return Err(Failure::TooSlow),
        };
        group.ended();
        if status.success() {
            return Ok(());
        }
        let printed = printed.into_inner().unwrap_or_else(PoisonError::into_inner);
        Err(Failure::Ended(last_line(&printed)))
    }
}

async fn listen(pipe: Option<impl AsyncRead + Unpin>, hear: &impl Fn(&str)) {
    let Some(mut pipe) = pipe else { return };
    let mut part = [0; 4096];
    while let Ok(count @ 1..) = pipe.read(&mut part).await {
        hear(&String::from_utf8_lossy(&part[..count]));
    }
}

/// The maker's own installer.
fn installer(agent: AgentId) -> &'static str {
    match (agent, cfg!(windows)) {
        (AgentId::Codex, true) => "https://chatgpt.com/codex/install.ps1",
        (AgentId::Codex, false) => "https://chatgpt.com/codex/install.sh",
        (AgentId::Claude, true) => "https://claude.ai/install.ps1",
        (AgentId::Claude, false) => "https://claude.ai/install.sh",
        (AgentId::Agy, true) => "https://antigravity.google/cli/install.ps1",
        (AgentId::Agy, false) => "https://antigravity.google/cli/install.sh",
        (AgentId::Api | AgentId::Byok | AgentId::Grok | AgentId::Cursor, _) => "",
    }
}

fn sign_in(agent: AgentId) -> &'static [&'static str] {
    match agent {
        AgentId::Claude => &["auth", "login"],
        _ => &["login"],
    }
}

/// Without the colors and cursor moves meant for a terminal.
fn plain(text: &str) -> String {
    static CODES: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)?|.)").unwrap()
    });
    CODES.replace_all(text, "").into_owned()
}

/// The last line with words, not an address and not longer than fits.
fn last_line(printed: &str) -> String {
    let printed = plain(printed);
    let mut lines = printed.split(['\n', '\r']).map(str::trim);
    let line = lines.rfind(|line| line.chars().any(char::is_alphanumeric) && !line.starts_with("http"));
    // installers draw a turning wheel with these in front of the words
    let wheel = |c: char| c.is_whitespace() || ('\u{2800}'..='\u{28ff}').contains(&c);
    line.unwrap_or_default().trim_start_matches(wheel).chars().take(200).collect()
}

/// The page to sign in at, once its line is complete.
fn address(printed: &str) -> Option<String> {
    let printed = plain(printed);
    let complete = &printed[..printed.rfind(['\n', '\r'])?];
    let mut words = complete.split_whitespace();
    let found = words.rfind(|word| word.starts_with("https://") && word.contains('?'))?;
    Some(found.to_owned())
}

#[cfg(all(test, unix))]
mod tests {
    use std::{fs, os::unix::fs::PermissionsExt, path::Path, time::Instant};

    use super::*;

    fn setup(home: &Path, script: &str) -> Setup {
        let path = home.join("agy");
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        Setup::new(format!("{}:/bin:/usr/bin", home.display()), reqwest::Client::new())
    }

    async fn until(setup: &Setup, is_there: impl Fn(&Progress) -> bool) -> Progress {
        let started = Instant::now();
        loop {
            let progress = setup.progress().remove(&AgentId::Agy).unwrap();
            if is_there(&progress) {
                return progress;
            }
            assert!(started.elapsed() < Duration::from_secs(10), "{progress:?}");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    #[tokio::test]
    async fn signing_in_shows_the_page_and_takes_the_code() {
        let home = tempfile::tempdir().unwrap();
        let script = "[ \"$1\" = login ] || exit 9\nprintf 'Open \\033[1mthis\\033[0m:\\n\\n  https://a.example/auth?x=1&y=2\\n\\nPaste the code > '\nread code\n[ \"$code\" = 'abc 1' ] || { echo wrong code >&2; exit 1; }\necho welcome";
        let setup = setup(home.path(), script);
        assert!(matches!(setup.enter_code(AgentId::Agy, "abc 1"), Err(SetupError::NotWaiting)));
        setup.start(AgentId::Agy, Work::SignIn).unwrap();
        let waiting = until(&setup, |p| p.line.starts_with("Paste")).await;
        assert_eq!(waiting.address.as_deref(), Some("https://a.example/auth?x=1&y=2"));
        assert!(matches!(setup.enter_code(AgentId::Agy, "a\nb"), Err(SetupError::BadCode)));
        setup.enter_code(AgentId::Agy, " abc 1\n").unwrap();
        let done = until(&setup, |p| p.state != State::Running).await;
        assert_eq!((done.state, done.line.as_str(), done.address), (State::Done, "welcome", None));

        setup.start(AgentId::Agy, Work::SignIn).unwrap();
        until(&setup, |p| p.line.starts_with("Paste")).await;
        setup.enter_code(AgentId::Agy, "no").unwrap();
        let failed = until(&setup, |p| p.state != State::Running).await;
        assert_eq!((failed.state, failed.line.as_str()), (State::Failed, "It stopped early: wrong code"));
    }

    #[tokio::test]
    async fn stopping_ends_every_program() {
        let home = tempfile::tempdir().unwrap();
        let alive = home.path().join("alive");
        let script = format!("(sleep 1; touch '{}') &\necho started\nwait", alive.display());
        let setup = setup(home.path(), &script);
        setup.start(AgentId::Agy, Work::SignIn).unwrap();
        setup.start(AgentId::Agy, Work::SignIn).unwrap();
        until(&setup, |p| p.line == "started").await;
        setup.stop(AgentId::Agy);
        assert!(setup.progress().is_empty());
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert!(!alive.exists());
    }

    #[tokio::test]
    async fn only_agents_with_a_program_can_be_set_up() {
        let home = tempfile::tempdir().unwrap();
        let setup = setup(home.path(), "exit 0");
        assert!(matches!(setup.start(AgentId::Api, Work::Install), Err(SetupError::NoProgram)));
        setup.start(AgentId::Codex, Work::SignIn).unwrap();
        for _ in 0..200 {
            if setup.progress()[&AgentId::Codex].state == State::Failed {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("a missing program must fail");
    }

    #[test]
    fn a_line_starts_with_its_words() {
        assert_eq!(last_line("⠋ Downloading\r⠙ Downloading release\n⠹ \n"), "Downloading release");
    }

    #[test]
    fn an_address_counts_once_its_line_is_complete() {
        assert_eq!(address("Go to https://a.example/x?code=1"), None);
        assert_eq!(address("Go to https://a.example/x?code=1\n").as_deref(), Some("https://a.example/x?code=1"));
        assert_eq!(address("See https://a.example/help\n"), None);
    }
}
