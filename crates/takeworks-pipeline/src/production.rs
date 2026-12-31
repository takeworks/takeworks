//! One video while the app is open: its file, the work on it, and what an agent writes at this moment.

use std::{
    collections::{BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::SystemTime,
};

use serde::Serialize;
use serde_json::Value;
use takeworks_agent::turn::Inbox;
use takeworks_timeline::{History, Item};
use takeworks_video::{
    Language, Message, StepName, StepState, Truthy, Video, Videos, Work, remove_partial_copies, unique_title,
};
use tokio::sync::Notify;

use crate::{Error, Events, error::STOPPED, text::is_same_but_numbers};

/// How many lines of work a step keeps.
const MOST_JOBS: usize = 40;

/// Seconds since 1970.
pub(crate) fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// Text an agent is writing, for the screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Live {
    /// Counts the texts of this video. 0: nothing is being written.
    pub n: u64,
    /// `script` or `story`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// The words so far.
    pub text: String,
    /// Whether it is complete.
    pub ended: bool,
}

/// How far the captions are.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Captioning {
    /// Whether they are being made.
    #[serde(rename = "running")]
    pub is_running: bool,
    /// What it does now.
    pub step: String,
    /// The name of the file it is at.
    pub file: String,
    /// Why there are none.
    pub problem: String,
}

#[derive(Debug, Default)]
struct Writing {
    live: Option<Live>,
    count: u64,
    /// JSON of a file the agent is writing, in the pieces it came in.
    file: Option<String>,
}

#[derive(Debug)]
struct State {
    video: Video,
    /// Ends the work at hand. `None`: nobody works on it.
    stop: Option<Arc<Notify>>,
    /// Reaches the agent that is drawing.
    inbox: Option<Arc<Inbox>>,
}

/// One video.
#[derive(Debug)]
pub struct Production {
    id: String,
    videos: Videos,
    events: Events,
    state: Mutex<State>,
    writing: Mutex<Writing>,
    /// Stops the work on the folder for other editors.
    pub(crate) stop_package: Notify,
    /// Stops the search for a lesson.
    pub(crate) stop_lesson: Notify,
    pub(crate) is_citing: AtomicBool,
    /// Whether files of the timeline are being copied, quick ones and videos, and what stops that.
    pub(crate) is_copying: [AtomicBool; 3],
    pub(crate) stop_copies: Notify,
    /// Its files still have the names of an older version. Nothing may be changed before the next start.
    is_held: AtomicBool,
    /// Whether clearer-voice audio files are being prepared in the background.
    pub(crate) is_clearing_voice: AtomicBool,
    /// `(clip, strength)` pairs whose clearer-voice run failed; skipped until the user changes something.
    pub(crate) failed_clear_voice: Mutex<BTreeSet<(String, &'static str)>>,
    /// What is being done for captions, and what stops that.
    pub(crate) captioning: Mutex<Captioning>,
    pub(crate) stop_captions: Notify,
    /// Changes of the timeline to go back to, once they were read. Held while the timeline changes.
    pub(crate) history: Mutex<Option<History>>,
    /// The revision an agent's last change in this turn left. Its next one belongs to the same step to undo.
    pub(crate) agent_step: Mutex<Option<u64>>,
    /// What the picture in the list of videos was drawn from.
    pub(crate) cover: Mutex<Option<String>>,
    /// When something was last changed by hand on the page, and whether somebody waits to photograph it.
    pub(crate) last_edit: Mutex<Option<std::time::Instant>>,
    pub(crate) is_renewing: AtomicBool,
    /// Held while a picture gets its file name.
    pub(crate) adding_picture: tokio::sync::Mutex<()>,
    /// Held while a command looks whether it can be done and does it, so that two windows never do so at once.
    pub(crate) command: tokio::sync::Mutex<()>,
    /// Held while the sound of the page is taken apart.
    pub(crate) taking_apart: tokio::sync::Mutex<()>,
    /// What the timeline was when the export that is going on began.
    pub(crate) exported: Mutex<Option<(Vec<Item>, Option<String>)>>,
}

impl Production {
    fn new(video: Video, videos: Videos, events: Events) -> Self {
        Self {
            id: video.id.clone(),
            videos,
            events,
            state: Mutex::new(State { video, stop: None, inbox: None }),
            writing: Mutex::default(),
            stop_package: Notify::new(),
            stop_lesson: Notify::new(),
            is_citing: AtomicBool::new(false),
            is_copying: Default::default(),
            stop_copies: Notify::new(),
            is_held: AtomicBool::new(false),
            is_clearing_voice: AtomicBool::new(false),
            failed_clear_voice: Mutex::default(),
            captioning: Mutex::default(),
            stop_captions: Notify::new(),
            history: Mutex::default(),
            agent_step: Mutex::default(),
            cover: Mutex::default(),
            last_edit: Mutex::default(),
            is_renewing: AtomicBool::new(false),
            adding_picture: tokio::sync::Mutex::default(),
            command: tokio::sync::Mutex::default(),
            taking_apart: tokio::sync::Mutex::default(),
            exported: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn writing(&self) -> MutexGuard<'_, Writing> {
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Its id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Its folder.
    pub fn folder(&self) -> PathBuf {
        self.videos.folder(&self.id)
    }

    /// The folder with its page.
    pub fn web(&self) -> PathBuf {
        self.videos.web(&self.id)
    }

    /// Looks at the video. `look` must not take long.
    pub fn read<T>(&self, look: impl FnOnce(&Video) -> T) -> T {
        look(&self.state().video)
    }

    /// The video as it is now.
    pub fn video(&self) -> Video {
        self.read(Video::clone)
    }

    /// Changes the video, saves it and tells the windows.
    pub fn change<T>(&self, change: impl FnOnce(&mut Video) -> T) -> T {
        self.change_locked(&mut self.state(), change)
    }

    fn change_locked<T>(&self, state: &mut State, change: impl FnOnce(&mut Video) -> T) -> T {
        let result = change(&mut state.video);
        state.video.revision += 1;
        if !self.is_held()
            && let Err(e) = self.videos.write(&state.video)
        {
            takeworks_video::diagnostic!("could not save {}: {e}", self.id);
        }
        self.events.changed(&state.video);
        result
    }

    /// Why the video cannot be used now, for the user.
    pub fn held(&self) -> Option<String> {
        self.is_held().then(|| self.read(|video| video.error.clone().unwrap_or_default()))
    }

    fn is_held(&self) -> bool {
        self.is_held.load(Ordering::Relaxed)
    }

    // ---- work

    /// Whether somebody works on it.
    pub fn is_running(&self) -> bool {
        self.state().stop.is_some()
    }

    /// Claims the video for one piece of work. `None`: it is being worked on already. The answer ends the work.
    pub(crate) fn claim(&self) -> Option<Arc<Notify>> {
        let mut state = self.state();
        if state.stop.is_some() || self.is_held() {
            return None;
        }
        let stop = Arc::new(Notify::new());
        state.stop = Some(stop.clone());
        self.change_locked(&mut state, |video| (video.error, video.needs_user) = (None, false));
        Some(stop)
    }

    /// Ends the claim, unless `is_unfinished` finds something that came in meanwhile. Nothing can slip in between.
    pub(crate) fn release_unless(&self, is_unfinished: impl FnOnce(&Video) -> bool) -> bool {
        let mut state = self.state();
        if is_unfinished(&state.video) {
            return false;
        }
        state.stop = None;
        self.change_locked(&mut state, |_| ());
        true
    }

    /// Stops the work at hand.
    pub(crate) fn stop(&self) {
        if let Some(stop) = &self.state().stop {
            stop.notify_one();
        }
    }

    /// Leaves the video in order after work that did not finish.
    pub(crate) fn give_up(&self, reason: &str) {
        self.quiet();
        self.change(|video| interrupted(video, reason));
    }

    /// The same for an error, which says who can do something about it.
    pub(crate) fn failed(&self, error: &Error) {
        if !error.is_for_user() {
            takeworks_video::diagnostic!("{}: {error:?}", self.id());
        }
        self.quiet();
        self.change(|video| {
            interrupted(video, &error.told());
            video.needs_user = error.needs_user();
        });
    }

    // ---- what the user sees

    /// Shows a line of work. One that only counts on ("2 of 56 MB") takes the place of the one before it.
    pub fn step(&self, line: &str) {
        self.change(|video| {
            let jobs = match (video.current, &mut video.editing) {
                (Some(step), _) => &mut video.steps.get(step).jobs,
                (None, Some(work)) => &mut work.jobs,
                (None, None) => return,
            };
            match jobs.last_mut() {
                Some((last, _)) if last == line => {}
                Some((last, _)) if is_same_but_numbers(last, line) => line.clone_into(last),
                _ => jobs.push((line.to_owned(), now())),
            }
            let extra = jobs.len().saturating_sub(MOST_JOBS);
            jobs.drain(..extra);
        });
    }

    /// The step at work is done.
    pub(crate) fn end_step(&self, step: StepName) {
        self.writing().live = None;
        self.change(|video| {
            let state = video.steps.get(step);
            (state.state, state.ended) = (StepState::Done, Some(now()));
            video.current = None;
        });
    }

    /// Work that belongs to no step begins.
    pub(crate) fn begin(&self, line: &str) {
        self.change(|video| {
            video.current = None;
            let jobs = if line.is_empty() { Vec::new() } else { vec![(line.to_owned(), now())] };
            video.editing = Some(Work { started: now(), jobs, ..Work::default() });
        });
    }

    /// Adds a message to the conversation.
    pub(crate) fn add(&self, mut message: Message, app: Language) {
        self.change(|video| {
            message.at = now();
            message.lang = Some(video.talk_language(app));
            video.messages.push(message);
        });
    }

    /// The agent or the app says something. The work done before it goes with it, so it can be opened and read.
    pub(crate) fn say(&self, mut message: Message, agent: &str, app: Language) {
        self.writing().live = None;
        message.from_agent = Truthy(true);
        message.agent = Some(agent.to_owned());
        message.work = self.read(|video| {
            let work = video.editing.as_ref()?;
            let jobs = work.jobs.get(work.told..).filter(|jobs| !jobs.is_empty())?;
            let started = if work.told > 0 { jobs[0].1 } else { work.started };
            Some(Work { started, ended: Some(now()), jobs: jobs.to_vec(), ..Work::default() })
        });
        if message.work.is_some() {
            self.change(|video| {
                if let Some(work) = &mut video.editing {
                    work.told = work.jobs.len();
                }
            });
        }
        self.add(message, app);
    }

    // ---- what the agent writes right now

    /// What is being written.
    pub fn live(&self) -> Live {
        self.writing().live.clone().unwrap_or_default()
    }

    pub(crate) fn start_text(&self, kind: &'static str) {
        let mut writing = self.writing();
        writing.count += 1;
        writing.live = Some(Live { n: writing.count, kind, ..Live::default() });
    }

    pub(crate) fn write(&self, write: impl FnOnce(&mut String)) {
        if let Some(live) = &mut self.writing().live {
            write(&mut live.text);
        }
    }

    pub(crate) fn end_text(&self) {
        if let Some(live) = &mut self.writing().live {
            live.ended = true;
        }
    }

    /// Nothing is being written any more.
    pub(crate) fn quiet(&self) {
        {
            let mut writing = self.writing();
            (writing.live, writing.file) = (None, None);
        }
        self.state().inbox = None;
    }

    /// The agent starts to write a file, or is done with it.
    pub(crate) fn writes_file(&self, is_writing: bool) {
        self.writing().file = is_writing.then(String::new);
    }

    pub(crate) fn add_to_file(&self, piece: &str) {
        if let Some(file) = &mut self.writing().file {
            file.push_str(piece);
        }
    }

    /// The JSON of a file while it is written.
    pub(crate) fn unfinished_file(&self) -> Option<String> {
        self.writing().file.clone()
    }

    // ---- messages for an agent at work

    pub(crate) fn set_inbox(&self, inbox: Option<Arc<Inbox>>) {
        self.state().inbox = inbox;
    }

    pub(crate) fn inbox(&self) -> Option<Arc<Inbox>> {
        self.state().inbox.clone()
    }

    /// Hands the agent that is drawing a message. False: none is.
    pub(crate) fn tell_agent(&self, text: String) -> bool {
        self.inbox().is_some_and(|inbox| inbox.send(text))
    }
}

/// Marks work that did not finish.
fn interrupted(video: &mut Video, reason: &str) {
    video.error = Some(reason.chars().take(400).collect::<String>()).filter(|reason| reason != STOPPED);
    if let Some(step) = video.current.take() {
        let step = video.steps.get(step);
        (step.state, step.ended) = (StepState::Stopped, Some(now()));
    }
    video.request.take_if(|request| request.kind == "tools");
    for call in video.tools.iter_mut().filter(|call| call.st == "running") {
        "failed".clone_into(&mut call.st);
        call.ended = Some(now());
    }
    (video.editing, video.until, video.wants_export) = (None, None, false);
}

/// The app was closed before a finished video was where the user wanted it. Nobody would look for it otherwise.
fn tell_unsaved(video: &mut Video, target: &str) {
    remove_partial_copies(Path::new(target));
    video.steps.reset([StepName::Export]);
    video.save_to = None;
    video.error = Some("The app closed before the video was saved where you wanted it. Export it again".into());
}

/// Every video.
#[derive(Debug)]
pub struct Productions {
    /// The folders.
    pub videos: Videos,
    /// Where changes are told.
    pub events: Events,
    all: RwLock<HashMap<String, Arc<Production>>>,
}

impl Productions {
    /// Opens every video. Work that was going on when the app closed counts as stopped.
    pub fn open(videos: Videos, events: Events) -> Self {
        let mut all = HashMap::new();
        for id in videos.ids() {
            crate::old_drafts::clear(&videos.folder(&id));
            let brought = crate::new_names::bring_video(&videos.folder(&id));
            let mut video = match videos.read(&id) {
                Ok(video) => video,
                Err(e) => {
                    takeworks_video::diagnostic!("could not open {id}: {e}");
                    continue;
                }
            };
            if let Err(why) = brought {
                video.error = Some(why.to_owned());
                let production = Production::new(video, videos.clone(), events.clone());
                production.is_held.store(true, Ordering::Relaxed);
                all.insert(id, Arc::new(production));
                continue;
            }
            video.package.take_if(|package| package.st == "running");
            video.request.take_if(|request| request.kind == "tools");
            if let Some(lesson) = video.lesson.as_mut().filter(|lesson| lesson.st == "running") {
                lesson.st.clear();
            }
            let is_at_work = video.is_at_work();
            let is_saving = is_at_work || video.steps.is_done(StepName::Export);
            let unsaved = video.save_to.clone().filter(|target| is_saving && !target.is_empty());
            if is_at_work {
                interrupted(&mut video, STOPPED);
            }
            if let Some(target) = &unsaved {
                tell_unsaved(&mut video, target);
            }
            if (is_at_work || unsaved.is_some())
                && let Err(e) = videos.write(&video)
            {
                takeworks_video::diagnostic!("could not save {id}: {e}");
            }
            all.insert(id, Arc::new(Production::new(video, videos.clone(), events.clone())));
        }
        Self { videos, events, all: RwLock::new(all) }
    }

    /// One video.
    pub fn get(&self, id: &str) -> Option<Arc<Production>> {
        self.all.read().unwrap_or_else(PoisonError::into_inner).get(id).cloned()
    }

    /// Every video, newest first.
    pub fn list(&self) -> Vec<Arc<Production>> {
        let mut all: Vec<_> = self.all.read().unwrap_or_else(PoisonError::into_inner).values().cloned().collect();
        all.sort_by(|a, b| b.read(|video| video.created).total_cmp(&a.read(|video| video.created)));
        all
    }

    /// Whether anything is being made.
    pub fn is_busy(&self) -> bool {
        self.list().iter().any(|production| production.is_running())
    }

    /// Adds a new video. Its folder is there already.
    pub(crate) fn add(&self, video: Video) -> Arc<Production> {
        let production = Arc::new(Production::new(video, self.videos.clone(), self.events.clone()));
        let mut all = self.all.write().unwrap_or_else(PoisonError::into_inner);
        all.insert(production.id.clone(), production.clone());
        production
    }

    /// Forgets a video whose folder is gone.
    pub(crate) fn forget(&self, id: &str) {
        self.all.write().unwrap_or_else(PoisonError::into_inner).remove(id);
        self.events.removed(id);
    }

    /// A title no other video has.
    pub(crate) fn unique_title(&self, title: &str, except: &str) -> String {
        let titles = self.list().into_iter().filter(|other| other.id != except);
        let titles: Vec<String> = titles.map(|other| other.read(|video| video.name.clone())).collect();
        unique_title(title, &titles)
    }

    /// Lets go of a project that was removed.
    pub fn leave_project(&self, project: &str) {
        for production in self.list() {
            if production.read(|video| video.project.as_deref() == Some(project)) {
                production.change(|video| video.project = None);
            }
        }
    }
}

/// A plain message.
pub(crate) fn words(text: impl Into<String>) -> Message {
    Message { text: text.into(), ..Message::default() }
}

/// The value as the file has it.
pub(crate) fn json_of(value: impl Serialize) -> Value {
    serde_json::to_value(value).unwrap_or_default()
}
