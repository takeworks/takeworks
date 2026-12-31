//! Installs voices and the models for hearing while the user does something else.

use std::{
    collections::BTreeMap,
    fs,
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
};

use serde::Serialize;
use takeworks_programs::Stop;

use crate::{
    Engine, Error, Item, LocalVoice, Narrator, Result, download,
    packs::{Packs, TESTED},
    work::busy,
};

/// Space that must stay free besides the files.
const SPARE: u64 = 2_000_000_000;
/// The test reading is longer than a second of sound.
const SHORTEST_TEST: u64 = 40_000;

/// How far an install is.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    /// What it is doing now, or why it failed.
    #[serde(rename = "jobs")]
    pub step: String,
    /// Whether it still runs.
    #[serde(rename = "st")]
    pub state: State,
    /// Bytes that are here.
    pub done: u64,
    /// Bytes in all.
    pub total: u64,
}

/// Whether an install still runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// It runs.
    Running,
    /// Everything is in place.
    Done,
    /// It ended early.
    Failed,
    /// The user stopped it.
    #[serde(rename = "")]
    Stopped,
}

#[derive(Debug)]
struct Job {
    progress: Progress,
    done: Arc<AtomicU64>,
    task: Option<tokio::task::AbortHandle>,
}

/// Runs at most one install of each item.
#[derive(Debug, Clone)]
pub struct Installer {
    narrator: Narrator,
    jobs: Arc<Mutex<BTreeMap<Item, Job>>>,
}

impl Installer {
    /// Tests each voice with this narrator.
    pub fn new(narrator: Narrator) -> Self {
        Self { narrator, jobs: Arc::default() }
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, BTreeMap<Item, Job>> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How far every install of this session is.
    pub fn progress(&self) -> BTreeMap<Item, Progress> {
        let shown = |job: &Job| match job.progress.state {
            State::Running => Progress { done: job.done.load(Ordering::Relaxed), ..job.progress.clone() },
            _ => job.progress.clone(),
        };
        self.jobs().iter().map(|(item, job)| (*item, shown(job))).collect()
    }

    /// Starts to install. `free` is the free space of the disk, where it is known.
    pub fn start(&self, item: Item, free: Option<u64>) -> Result<()> {
        let mut jobs = self.jobs();
        if jobs.get(&item).is_some_and(|job| job.progress.state == State::Running) {
            return Ok(());
        }
        let total: u64 = Packs::pack(item).downloads.iter().map(|download| download.size).sum();
        let needed = self.narrator.packs.size(item) + SPARE;
        if free.is_some_and(|free| free < needed) {
            return Err(Error::NoSpace(needed.div_ceil(1_000_000_000)));
        }
        let done = Arc::new(AtomicU64::new(0));
        let progress = Progress { step: "Preparing".into(), state: State::Running, done: 0, total };
        let (installer, counter) = (self.clone(), done.clone());
        let task = tokio::spawn(async move {
            let result = installer.install(item, &counter).await;
            let (state, step) = match result {
                Ok(()) => (State::Done, String::new()),
                Err(e) => (State::Failed, e.to_string()),
            };
            installer.update(item, |progress| {
                (progress.state, progress.step) = (state, step);
                progress.done = if state == State::Done { total } else { counter.load(Ordering::Relaxed) };
            });
        });
        jobs.insert(item, Job { progress, done, task: Some(task.abort_handle()) });
        Ok(())
    }

    /// Stops an install. What is here already is kept for the next time.
    pub fn stop(&self, item: Item) {
        if let Some(job) = self.jobs().get_mut(&item).filter(|job| job.progress.state == State::Running) {
            if let Some(task) = job.task.take() {
                task.abort();
            }
            job.progress = Progress {
                step: String::new(),
                state: State::Stopped,
                done: job.done.load(Ordering::Relaxed),
                ..job.progress.clone()
            };
        }
    }

    /// Stops everything, when the app closes.
    pub fn close(&self) {
        for item in [Item::Transcribe, Item::TranscribeLarge, Item::English, Item::Vietnamese] {
            self.stop(item);
        }
    }

    fn update(&self, item: Item, change: impl FnOnce(&mut Progress)) {
        if let Some(job) = self.jobs().get_mut(&item) {
            change(&mut job.progress);
        }
    }

    fn say(&self, item: Item, step: &str) {
        self.update(item, |progress| step.clone_into(&mut progress.step));
    }

    async fn install(&self, item: Item, done: &AtomicU64) -> Result<()> {
        let packs = &self.narrator.packs;
        let home = packs.home(item);
        fs::create_dir_all(&home)?;
        self.say(item, "Downloading");
        let client = download::client(false)?;
        let missing = packs.missing(item);
        let here = Packs::pack(item).downloads.iter().filter(|all| !missing.iter().any(|one| one.url == all.url));
        done.store(here.map(|download| download.size).sum(), Ordering::Relaxed);
        for download in missing {
            download::fetch(&client, download, &home, done).await?;
        }
        let test = match item {
            Item::Transcribe | Item::TranscribeLarge => return Ok(()),
            Item::English => (LocalVoice::parse("kokoro:af_heart"), "Hello, this is your free voice."),
            Item::Vietnamese => (Some(LocalVoice::narrator()), "Xin chào, đây là giọng đọc của TakeWorks."),
        };
        let (Some(voice), text) = test else { return Ok(()) };
        self.say(item, "Testing the voice");
        // the mark comes first, because only a marked folder is used; it goes away when the test fails
        let mark = home.join(TESTED);
        fs::write(&mark, "1")?;
        let narrator = self.narrator.clone();
        let tested = busy(move |stop| test_voice(&narrator, &voice, text, stop)).await;
        if tested.is_err() {
            fs::remove_file(mark)?;
        }
        tested
    }
}

fn test_voice(narrator: &Narrator, voice: &LocalVoice, text: &str, stop: &Stop) -> Result<()> {
    let folder = tempfile::tempdir()?;
    let sound = folder.path().join("test.wav");
    let engine: Engine = voice.engine;
    narrator.speak(engine, vec![(text.to_owned(), voice.name.clone(), sound.clone())], folder.path(), stop)?;
    let size = fs::metadata(sound).map_or(0, |about| about.len());
    if size < SHORTEST_TEST { Err(Error::Silent) } else { Ok(()) }
}
