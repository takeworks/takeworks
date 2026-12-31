//! Recording the screen: starts our recorder (`assets/mac/record-screen.swift`), follows what it says, and puts the
//! file into Footage and onto the timeline. The recorder asks what to record and shows the bar with Stop.
//!
//! The recorder ends by itself when its stdin closes, so a recording never outlives the app and is never lost with it.
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use axum::http::StatusCode;
use serde_json::{Value, json};
use takeworks_library::Footage;
use takeworks_programs::{Run, Stop, arguments, command};
use takeworks_settings::Language;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin},
};

use crate::{
    commands::{Refusal, Reply, SPARE_BYTES, bad_request, refuse, with_library},
    gateway::Gateway,
    save_dialog, system,
};

/// A picture of this size, like `1280x720`, is drawn instead of asking for the screen. For tests.
const MADE: &str = "TAKEWORKS_MADE_SCREEN";
/// What was picked for that picture: number, width and height of a window, like `7 960 632`. Else the whole screen.
const PICKED: &str = "TAKEWORKS_MADE_PICK";
/// What becomes of its sound: `silent`, `missing` or `nothing`. Else a tone.
const SOUND: &str = "TAKEWORKS_MADE_SOUND";
/// The number of the one window or screen that may be recorded. Our programs see nothing of the app's environment, so the
/// recorder gets it as an argument, and it records nothing when it cannot read it.
const ONLY: &str = "TAKEWORKS_ONLY";
/// How long the app waits for the file when it quits.
const PATIENCE: Duration = Duration::from_secs(60);

/// What happens to the one recording there can be, as windows see it.
#[derive(Debug, Default)]
struct Now {
    state: Value,
    /// Speaks to the recorder.
    recorder: Option<ChildStdin>,
}

static NOW: Mutex<Option<Now>> = Mutex::new(None);

fn now() -> MutexGuard<'static, Option<Now>> {
    NOW.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What there is to say: `{"available", "state", "video", …}`. `state` is missing when nothing is recorded.
pub fn view(c: &Gateway) -> Value {
    let mut view = now().as_ref().map_or_else(|| json!({}), |now| now.state.clone());
    view["available"] = json!(c.desk.camera.can_record_screen());
    view
}

/// Nothing is recorded any more, there is only something to say about it.
fn is_over(state: &Value) -> bool {
    matches!(state["state"].as_str(), Some("failed" | "kept"))
}

fn tell(c: &Gateway, state: Value) {
    if let Some(now) = now().as_mut() {
        now.state = state;
    }
    c.tell(json!({"screen": 1}));
}

/// `{"do": "start", "video", "kind": "window" or "screen", "sound", "voice", "index"}`, `stop`, `forget` the last problem, or `settings` to open the
/// page of the system where a permission is given. Only the user gives it.
pub async fn change(c: &Arc<Gateway>, input: Value) -> Reply {
    match input["do"].as_str() {
        Some("start") => start(c, &input).await?,
        Some("stop") => say("stop").await,
        Some("forget") => {
            now().take_if(|now| is_over(&now.state));
            c.tell(json!({"screen": 1}));
        }
        Some("settings") => {
            let page = if input["what"] == "voice" { "Privacy_Microphone" } else { "Privacy_ScreenCapture" };
            system::open_link(&format!("x-apple.systempreferences:com.apple.preference.security?{page}"));
        }
        _ => return Err(bad_request()),
    }
    Ok(view(c))
}

async fn say(word: &str) {
    // taken out for the moment, because nothing may wait while the lock is held
    let recorder = now().as_mut().and_then(|now| now.recorder.take());
    if let Some(mut recorder) = recorder {
        let _ = recorder.write_all(format!("{word}\n").as_bytes()).await;
        if let Some(now) = now().as_mut() {
            now.recorder = Some(recorder);
        }
    }
}

async fn start(c: &Arc<Gateway>, input: &Value) -> Result<(), Refusal> {
    if !matches!(input["kind"].as_str(), Some("window" | "screen")) {
        return Err(bad_request());
    }
    let video = input["video"].as_str().unwrap_or_default().to_owned();
    if c.desk.productions.get(&video).is_none() {
        return Err(Refusal(StatusCode::NOT_FOUND, "This video no longer exists".into()));
    }
    {
        let mut now = now();
        if now.as_ref().is_some_and(|now| !is_over(&now.state)) {
            return Err(refuse("The screen is being recorded already"));
        }
        *now = Some(Now { state: json!({"state": "choosing", "video": video}), recorder: None });
    }
    c.tell(json!({"screen": 1}));
    let begun = begin(c, input).await;
    if begun.is_err() {
        *now() = None;
        c.tell(json!({"screen": 1}));
    }
    let (child, file) = begun?;
    let place = Place { video, index: input["index"].as_u64().map(|index| index as usize) };
    tokio::spawn(follow(c.clone(), child, file, place));
    Ok(())
}

/// Where the recording goes on the timeline.
#[derive(Debug, Clone)]
struct Place {
    video: String,
    index: Option<usize>,
}

/// Recordings lie here until they are in Footage, on the same disk.
fn folder(c: &Gateway) -> PathBuf {
    c.folders.library.join("footage/recordings")
}

async fn begin(c: &Gateway, input: &Value) -> Result<(Child, PathBuf), Refusal> {
    let folder = folder(c);
    std::fs::create_dir_all(&folder).map_err(takeworks_library::Error::Io)?;
    if system::free_bytes(&folder).is_some_and(|free| free < 2 * SPARE_BYTES) {
        return Err(refuse("This Mac does not have enough free space to record"));
    }
    let camera = c.desk.camera.clone();
    let program = tokio::task::spawn_blocking(move || camera.screen_recorder(&Stop::default())).await;
    let program = program.ok().and_then(Result::ok).flatten();
    let program = program.ok_or_else(|| refuse("The screen cannot be recorded on this computer"))?;
    let time = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let file = folder.join(format!("{time}.mov"));
    let mut recorder = command(program);
    recorder.arg(&file).arg("--kind").arg(input["kind"].as_str().unwrap_or_default());
    for (wish, word) in [("sound", "--sound"), ("voice", "--voice")] {
        if input[wish] == true {
            recorder.arg(word);
        }
    }
    if c.settings.read().is_ok_and(|settings| settings.language == Language::Vietnamese) {
        recorder.arg("--vietnamese");
    }
    if let Some((width, height)) = std::env::var(MADE).ok().as_deref().and_then(|size| size.split_once('x')) {
        recorder.args(["--made", width, height]);
        if let Ok(picked) = std::env::var(PICKED) {
            recorder.arg("--picked").args(picked.split(' '));
        }
        if let Ok(sound) = std::env::var(SOUND) {
            recorder.args(["--made-sound", &sound]);
        }
    }
    if let Some(only) = std::env::var_os(ONLY) {
        recorder.arg("--only").arg(only);
    }
    recorder.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = tokio::process::Command::from(recorder)
        .spawn()
        .map_err(|_| refuse("The screen cannot be recorded on this computer"))?;
    if let Some(now) = now().as_mut() {
        now.recorder = child.stdin.take();
    }
    Ok((child, file))
}

/// Listens until the recorder ends, then keeps what it made.
async fn follow(c: Arc<Gateway>, mut child: Child, file: PathBuf, place: Place) {
    let mut last = json!({});
    if let Some(output) = child.stdout.take() {
        let mut lines = BufReader::new(output).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let Ok(said) = serde_json::from_str::<Value>(&line) else { continue };
            let state = said["state"].as_str().unwrap_or_default().to_owned();
            if matches!(state.as_str(), "choosing" | "counting" | "recording") {
                // the window steps aside, unless it is what somebody wants to show
                if state == "counting" && said["shows_us"] != true {
                    save_dialog::show_window(false);
                }
                tell(&c, json!({"state": state, "video": place.video, "kind": said["kind"], "name": said["name"]}));
            }
            last = said;
        }
    }
    let _ = child.wait().await;
    let state = match last["state"].as_str() {
        Some("cancelled") => Value::Null,
        Some("failed") if !file.is_file() => {
            let refused = last["refused"] == true;
            json!({"state": "failed", "video": place.video, "what": last["what"], "refused": refused})
        }
        // also when the recorder broke off: the file is written in pieces
        _ => {
            tell(&c, json!({"state": "saving", "video": place.video}));
            match keep(&c, &file, &place).await {
                // kept all the same, but somebody should know before they edit it
                Ok(()) if matches!(last["sound"].as_str(), Some("silent" | "missing")) => {
                    json!({"state": "kept", "video": place.video, "what": last["sound"]})
                }
                Ok(()) => Value::Null,
                Err(problem) => {
                    json!({"state": "failed", "video": place.video, "what": "file", "problem": problem.1})
                }
            }
        }
    };
    if state.is_null() {
        *now() = None;
    } else if let Some(now) = now().as_mut() {
        (now.state, now.recorder) = (state, None);
    }
    save_dialog::show_window(true);
    c.tell(json!({"screen": 1}));
}

/// Puts the recording into Footage and onto the timeline, and follows its clicks. That is one step to take back
/// for the zoom and one for the clip.
async fn keep(c: &Gateway, file: &Path, place: &Place) -> Result<(), Refusal> {
    let footage = add(c, file, &format!("video:{}", place.video)).await?;
    c.tell(json!({"footage": 1}));
    let Some(production) = c.desk.productions.get(&place.video) else { return Ok(()) };
    let maker = c.desk.maker(production);
    maker.command("timeline", &json!({"do": "use", "footage": footage.id, "index": place.index})).await?;
    // without clicks, or where the timeline cannot do it, the clip simply stays as it is
    if let Some(item) = maker.latest_use(&footage.id) {
        let follow = json!({"do": "follow_clicks", "ids": [item], "strength": "medium"});
        let _ = maker.command("timeline", &json!({"do": "edit", "commands": [follow]})).await;
    }
    Ok(())
}

async fn add(c: &Gateway, file: &Path, scope: &str) -> Result<Footage, Refusal> {
    let is_vietnamese = c.settings.read().is_ok_and(|settings| settings.language == Language::Vietnamese);
    let name = if is_vietnamese { "Quay màn hình" } else { "Screen recording" };
    let (file, scope) = (file.to_owned(), scope.to_owned());
    with_library(c, move |library| {
        let whole = whole(&file);
        let extension = whole.extension().unwrap_or_default().to_string_lossy().into_owned();
        let added = library.add_footage(&whole, &format!("{name}.{extension}"), &scope, "")?;
        // it is in the library now
        for path in [file.clone(), beside(&file), beside(&whole), whole] {
            let _ = std::fs::remove_file(path);
        }
        Ok(added)
    })
    .await
}

fn beside(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".clicks.json");
    name.into()
}

/// The recording in one piece, with both sounds as one. When that fails, for example on a full disk, the file as it is.
fn whole(file: &Path) -> PathBuf {
    let made = file.with_extension("mp4");
    let sounds = |count: usize| -> Vec<std::ffi::OsString> {
        match count {
            0 => Vec::new(),
            1 => arguments!["-map", "0:a:0", "-c:a", "copy"],
            _ => arguments![
                "-filter_complex",
                "[0:a:0][0:a:1]amix=inputs=2:duration=longest:normalize=0,alimiter=limit=0.95:level=false[a]",
                "-map",
                "[a]",
                "-c:a",
                "aac",
                "-b:a",
                "192k"
            ],
        }
    };
    for count in [2, 1, 0] {
        let mut words = arguments!["-y", "-v", "error", "-i", file, "-map", "0:v:0", "-c:v", "copy"];
        words.extend(sounds(count));
        words.extend(arguments!["-movflags", "+faststart", &made]);
        if Run::ffmpeg(words).patience(Duration::from_secs(1800)).wait(&Stop::default()).is_ok() {
            let _ = std::fs::copy(beside(file), beside(&made));
            return made;
        }
    }
    let _ = std::fs::remove_file(&made);
    file.to_owned()
}

/// Recordings that were left when the app or the computer broke off go into Footage, for every video.
pub async fn rescue(c: Arc<Gateway>) {
    let Ok(files) = std::fs::read_dir(folder(&c)) else { return };
    for file in files.flatten().map(|entry| entry.path()).filter(|path| path.extension().is_some_and(|e| e == "mov")) {
        if add(&c, &file, "all").await.is_ok() {
            c.tell(json!({"footage": 1}));
        }
    }
}

/// Ends a recording before the app leaves, and waits until its file is kept.
pub async fn finish() {
    say("stop").await;
    let is_over = async {
        while now().as_ref().is_some_and(|now| !is_over(&now.state)) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    let _ = tokio::time::timeout(PATIENCE, is_over).await;
}
