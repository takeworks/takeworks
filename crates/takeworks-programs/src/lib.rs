//! Runs other programs such as `ffmpeg`.
//!
//! A program started here sees only the part of the environment it needs, opens no window, and can be
//! stopped together with everything it started.

mod environment;

use std::{
    ffi::{OsStr, OsString},
    io::{self, BufRead, BufReader, Read, Write},
    process::{self, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// Why a program did not do its work.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The work was called off.
    #[error("The work was stopped")]
    Stopped,
    /// It ran longer than it was allowed to.
    #[error("{0} took too long")]
    TooSlow(String),
    /// It ended with an error.
    #[error("{program}: {reason}")]
    Failed {
        /// Its name.
        program: String,
        /// The last words it printed.
        reason: String,
    },
    /// It could not be started.
    #[error("{program}: {reason}")]
    NotStarted {
        /// Its name.
        program: String,
        /// Why not.
        reason: io::Error,
    },
}

/// Calls work off from another thread. Copies belong together.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// Ends the work soon.
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Fails once the work was called off.
    pub fn check(&self) -> Result<(), Error> {
        if self.0.load(Ordering::Relaxed) { Err(Error::Stopped) } else { Ok(()) }
    }
}

/// A command with a clean environment, no window, and a group of its own: see [`Group`].
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.env_clear().envs(environment::needed());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, NO_WINDOW);
    command
}

/// Keeps Windows from opening a console window.
#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Stops a program from [`command`] and everything it started when dropped, unless it ended.
#[derive(Debug)]
pub struct Group(Option<u32>);

impl Group {
    /// The group of the process with this id.
    pub fn new(id: Option<u32>) -> Self {
        Self(id)
    }

    /// The program ended by itself, so there is nothing to stop.
    pub fn ended(mut self) {
        self.0 = None;
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        let Some(id) = self.0 else { return };
        #[cfg(unix)]
        if let Some(group) = i32::try_from(id).ok().and_then(rustix::process::Pid::from_raw) {
            let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
        }
        #[cfg(windows)]
        {
            let mut stop = command("taskkill");
            let _ = stop.args(["/T", "/F", "/PID", &id.to_string()]).spawn();
        }
    }
}

/// What a finished program printed.
#[derive(Debug, Default)]
pub struct Printed {
    /// Its output.
    pub output: Vec<u8>,
    /// Its errors and warnings.
    pub errors: String,
}

/// Words and paths as arguments.
#[macro_export]
macro_rules! arguments {
    ($($word:expr),* $(,)?) => { vec![$(::std::ffi::OsString::from($word)),*] };
}

/// One run of a program.
#[derive(Debug)]
pub struct Run {
    program: OsString,
    arguments: Vec<OsString>,
    environment: Vec<(String, String)>,
    input: Vec<u8>,
    patience: Duration,
}

impl Run {
    /// Runs `program` with these arguments, for at most ten minutes.
    pub fn new(program: impl Into<OsString>, arguments: Vec<OsString>) -> Self {
        let (program, patience) = (program.into(), Duration::from_secs(600));
        Self { program, arguments, environment: Vec::new(), input: Vec::new(), patience }
    }

    /// `ffmpeg`, which replaces files without asking and prints only errors.
    pub fn ffmpeg(arguments: Vec<OsString>) -> Self {
        let mut all = arguments!["-hide_banner", "-v", "error", "-y"];
        all.extend(arguments);
        Self::new("ffmpeg", all)
    }

    /// Gives the program something to read.
    pub fn input(mut self, input: Vec<u8>) -> Self {
        self.input = input;
        self
    }

    /// Adds variables to its environment.
    pub fn environment(mut self, more: impl IntoIterator<Item = (String, String)>) -> Self {
        self.environment.extend(more);
        self
    }

    /// How long it may take.
    pub fn patience(mut self, patience: Duration) -> Self {
        self.patience = patience;
        self
    }

    /// Runs it until it ends or `stop` calls it off.
    pub fn wait(self, stop: &Stop) -> Result<Printed, Error> {
        self.run(stop, read_all)
    }

    /// The same, and `hear` gets each line of its output as soon as it is printed.
    pub fn wait_and_hear(self, stop: &Stop, hear: impl FnMut(&str) + Send + 'static) -> Result<Printed, Error> {
        self.run(stop, |pipe| thread::spawn(move || read_lines(pipe, hear)))
    }

    fn run(
        self,
        stop: &Stop,
        read: impl FnOnce(process::ChildStdout) -> thread::JoinHandle<Vec<u8>>,
    ) -> Result<Printed, Error> {
        let Self { program, arguments, environment, input, patience } = self;
        let name = || std::path::Path::new(&program).file_stem().unwrap_or(&program).to_string_lossy().into_owned();
        let broken = |reason| Error::NotStarted { program: name(), reason };
        stop.check()?;
        let mut command = command(&program);
        command.args(arguments).envs(environment);
        let stdin = if input.is_empty() { Stdio::null() } else { Stdio::piped() };
        command.stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped());
        let started = Instant::now();
        let mut child = command.spawn().map_err(broken)?;
        let group = Group::new(Some(child.id()));

        // each pipe has its own thread, so a full one never blocks the others
        let writer = child.stdin.take().map(|mut pipe| thread::spawn(move || drop(pipe.write_all(&input))));
        let output = child.stdout.take().map(read);
        let errors = child.stderr.take().map(read_all);
        let status = loop {
            if let Some(status) = child.try_wait().map_err(broken)? {
                break status;
            }
            let late = started.elapsed() > patience;
            if let Err(e) = stop.check().and(if late { Err(Error::TooSlow(name())) } else { Ok(()) }) {
                drop(group);
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            thread::sleep(Duration::from_millis(5));
        };
        group.ended();
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let text = |pipe: Option<thread::JoinHandle<Vec<u8>>>| pipe.and_then(|p| p.join().ok()).unwrap_or_default();
        let (output, errors) = (text(output), String::from_utf8_lossy(&text(errors)).into_owned());
        if status.success() {
            return Ok(Printed { output, errors });
        }
        Err(Error::Failed { program: name(), reason: last_words(&errors) })
    }
}

fn read_all(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut all = Vec::new();
        let _ = pipe.read_to_end(&mut all);
        all
    })
}

fn read_lines(pipe: impl Read, mut hear: impl FnMut(&str)) -> Vec<u8> {
    let (mut pipe, mut all, mut read) = (BufReader::new(pipe), Vec::new(), 0);
    while pipe.read_until(b'\n', &mut all).is_ok_and(|count| count > 0) {
        hear(String::from_utf8_lossy(&all[read..]).trim_end());
        read = all.len();
    }
    all
}

/// The end of a long text, where programs say what went wrong.
pub fn last_words(text: &str) -> String {
    let text = text.trim();
    text.chars().skip(text.chars().count().saturating_sub(300)).collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn shell(script: &str) -> Run {
        Run::new("sh", arguments!["-c", script])
    }

    #[test]
    fn a_program_sees_only_what_it_needs() {
        // cargo sets this one for every test
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        let one_more = [("SIZE".to_owned(), "9x16".to_owned())];
        let seen = shell("env").environment(one_more).wait(&Stop::default()).unwrap().output;
        let seen = String::from_utf8(seen).unwrap();
        assert!(seen.contains("PATH=") && seen.contains("SIZE=9x16") && !seen.contains("CARGO_"), "{seen}");
    }

    #[test]
    fn large_input_and_output_do_not_block() {
        let input = vec![7; 3_000_000];
        let done = Run::new("cat", Vec::new()).input(input.clone()).wait(&Stop::default()).unwrap();
        assert!(done.output == input);
    }

    #[test]
    fn lines_are_heard_while_it_runs() {
        let (tell, heard) = std::sync::mpsc::channel();
        let hear = move |line: &str| tell.send((line.to_owned(), Instant::now())).unwrap();
        let done = shell("echo one; sleep 0.3; printf two").wait_and_hear(&Stop::default(), hear).unwrap();
        assert_eq!(done.output, b"one\ntwo");
        let heard: Vec<_> = heard.iter().collect();
        assert_eq!((heard[0].0.as_str(), heard[1].0.as_str()), ("one", "two"));
        assert!(heard[1].1 - heard[0].1 > Duration::from_millis(150));
    }

    #[test]
    fn failures_say_why() {
        let failed = shell("echo no room >&2; exit 3").wait(&Stop::default()).unwrap_err();
        assert_eq!(failed.to_string(), "sh: no room");
        assert!(matches!(
            Run::new("no-such-program", Vec::new()).wait(&Stop::default()),
            Err(Error::NotStarted { .. })
        ));
    }

    #[test]
    fn stopping_reaches_what_the_program_started() {
        let slow = |stop: &Stop, patience| {
            // the inner sleep keeps the pipe open, so this only returns quickly when it was stopped too
            let started = Instant::now();
            let done = shell("sleep 20 & sleep 20").patience(patience).wait(stop);
            assert!(started.elapsed() < Duration::from_secs(5));
            done.unwrap_err()
        };
        let stop = Stop::default();
        let other = stop.clone();
        let stopper = thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            other.stop();
        });
        assert!(matches!(slow(&stop, Duration::from_secs(60)), Error::Stopped));
        stopper.join().unwrap();
        assert!(matches!(slow(&Stop::default(), Duration::from_millis(100)), Error::TooSlow(_)));
    }
}
