//! The icon in the macOS menu bar: what is being made right now, and a notification when a video needs the user.
#[cfg(target_os = "macos")]
use objc2_foundation::{NSNotification, NSNotificationCenter, NSString};
use serde::Deserialize;
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{
    AppHandle, Manager, Window, Wry,
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{TrayIcon, TrayIconBuilder},
};

const ID: &str = "takeworks";
/// macOS recolors a plain shape to suit the menu bar. Everywhere else the logo is shown as it is.
#[cfg(target_os = "macos")]
const ICON: &[u8] = include_bytes!("../icons/menu-bar.png");
#[cfg(not(target_os = "macos"))]
const ICON: &[u8] = include_bytes!("../icons/tray.png");
const LOOK_EVERY: Duration = Duration::from_secs(3);
const MOST_RECENT: usize = 5;

/// The parts of a video that matter here, as `/api/videos` sends them.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Video {
    id: String,
    name: String,
    running: bool,
    /// The step under way.
    current: Option<String>,
    /// When that step started, in seconds since 1970.
    started: Option<f64>,
    error: Option<serde_json::Value>,
    waiting: Option<serde_json::Value>,
    done: bool,
}

/// What the rest of the app decides. It is asked again on every look, so a change in Settings shows within seconds.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wishes {
    pub visible: bool,
    pub vietnamese: bool,
    /// A downloaded version waiting for a restart.
    pub update: Option<String>,
}

#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, Copy, PartialEq)]
enum Outcome {
    Done,
    Waiting,
    Stuck,
}

#[cfg(any(target_os = "macos", test))]
fn is_set(value: &Option<serde_json::Value>) -> bool {
    value.as_ref().is_some_and(|v| !matches!(v, serde_json::Value::Null | serde_json::Value::Bool(false)) && *v != "")
}

#[cfg(any(target_os = "macos", test))]
/// Videos that stopped since the last look, and how they ended. One stopped by the user is none of the three.
fn just_stopped<'a>(before: &HashSet<String>, now: &'a [Video]) -> Vec<(&'a Video, Outcome)> {
    now.iter()
        .filter(|v| !v.running && before.contains(&v.id))
        .filter_map(|v| {
            let outcome = match v {
                v if is_set(&v.error) => Outcome::Stuck,
                v if is_set(&v.waiting) => Outcome::Waiting,
                v if v.done => Outcome::Done,
                _ => return None,
            };
            Some((v, outcome))
        })
        .collect()
}

fn step_name(step: Option<&str>, vietnamese: bool) -> &'static str {
    let (english, native) = match step {
        Some("sources") => ("Finding sources", "Tìm nguồn"),
        Some("script") => ("Writing", "Soạn nội dung"),
        Some("voice") => ("Recording the voice", "Thu giọng đọc"),
        Some("visuals") => ("Drawing", "Dựng hình"),
        Some("check") => ("Checking", "Tự kiểm"),
        Some("export") => ("Exporting", "Xuất MP4"),
        _ => ("Editing", "Đang sửa"),
    };
    if vietnamese { native } else { english }
}

fn short(name: &str) -> String {
    let mut letters = name.chars();
    let start: String = letters.by_ref().take(38).collect();
    if letters.next().is_some() { format!("{}…", start.trim_end()) } else { start }
}

/// The text beside the icon: nothing at rest, how long the step has taken for one video, the count for several.
fn title(running: &[&Video], now: f64, vietnamese: bool) -> Option<String> {
    match running {
        [] => None,
        [one] => {
            let minutes = one.started.map_or(0, |s| ((now - s).max(0.0) / 60.0) as u64);
            Some(if minutes == 0 {
                step_name(one.current.as_deref(), vietnamese).into()
            } else {
                format!("{minutes} {}", if vietnamese { "phút" } else { "min" })
            })
        }
        several => Some(format!("{} video{}", several.len(), if vietnamese { "" } else { "s" })),
    }
}

/// One line of the menu. No id means it is only text.
type Line = (Option<String>, String);

/// The whole menu as text, so it is rebuilt only when something in it changed and never flickers while open.
fn lines(videos: &[Video], wishes: &Wishes) -> Vec<Option<Line>> {
    let say = |english: &str, vietnamese: &str| if wishes.vietnamese { vietnamese } else { english }.to_owned();
    let mut menu = Vec::new();
    let (running, resting): (Vec<_>, Vec<_>) = videos.iter().partition(|v| v.running);
    let video_line = |v: &Video, text: String| Some((Some(format!("video:{}", v.id)), text));
    if running.is_empty() {
        menu.push(Some((None, say("Nothing is being made", "Không có video nào đang làm"))));
    }
    for v in running {
        menu.push(video_line(v, format!("{}: {}", short(&v.name), step_name(v.current.as_deref(), wishes.vietnamese))));
    }
    if !resting.is_empty() {
        menu.push(None);
        menu.push(Some((None, say("Recent", "Gần đây"))));
        menu.extend(resting.iter().take(MOST_RECENT).map(|v| video_line(v, short(&v.name))));
    }
    menu.push(None);
    if let Some(version) = &wishes.update {
        menu.push(Some((
            Some("update".into()),
            format!("{} {version}", say("Restart to update to", "Khởi động lại để lên bản")),
        )));
    }
    menu.push(Some((Some("new".into()), say("New video", "Video mới"))));
    menu.push(Some((Some("open".into()), say("Open TakeWorks", "Mở TakeWorks"))));
    menu.push(Some((Some("settings".into()), say("Settings", "Cài đặt"))));
    menu.push(Some((Some("report-problem".into()), say("Report a problem", "Báo lỗi"))));
    menu.push(None);
    menu.push(Some((Some("exit".into()), say("Quit TakeWorks", "Thoát TakeWorks"))));
    menu
}

fn build_menu(app: &AppHandle, lines: &[Option<Line>]) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    for line in lines {
        match line {
            None => menu.append(&PredefinedMenuItem::separator(app)?)?,
            Some((None, text)) => menu.append(&MenuItem::new(app, text, false, None::<&str>)?)?,
            Some((Some(id), text)) => menu.append(&MenuItem::with_id(app, id, text, true, None::<&str>)?)?,
        }
    }
    Ok(menu)
}

/// The window was closed in full screen and hides as soon as macOS has left it.
#[cfg(target_os = "macos")]
static LEAVES: AtomicBool = AtomicBool::new(false);

/// Hides the window. One in full screen leaves that first, hidden there it would leave a black screen behind.
#[cfg(target_os = "macos")]
pub fn hide_window(window: &Window) {
    if LEAVES.load(Ordering::Relaxed) {
        return;
    }
    if !window.is_fullscreen().unwrap_or(false) {
        let _ = window.hide();
        return;
    }
    hide_after_full_screen(window.clone());
    LEAVES.store(true, Ordering::Relaxed);
    if window.set_fullscreen(false).is_err() {
        LEAVES.store(false, Ordering::Relaxed);
    }
}

#[cfg(not(target_os = "macos"))]
pub fn hide_window(window: &Window) {
    let _ = window.hide();
}

/// Listens once for the end of the full screen animation. `is_fullscreen` already says no when it begins.
#[cfg(target_os = "macos")]
#[allow(unsafe_code, reason = "macOS tells this only through a notification")]
fn hide_after_full_screen(window: Window) {
    static LISTENS: std::sync::Once = std::sync::Once::new();
    LISTENS.call_once(|| {
        let ended = block2::RcBlock::new(move |_: std::ptr::NonNull<NSNotification>| {
            // opened again in the meantime: it stays
            if LEAVES.swap(false, Ordering::Relaxed) {
                let _ = window.hide();
            }
        });
        let name = NSString::from_str("NSWindowDidExitFullScreenNotification");
        // SAFETY: the block owns what it uses, runs on the main thread and stays for as long as the app runs.
        let _listener = unsafe {
            NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
                Some(&name),
                None,
                None,
                &ended,
            )
        };
    });
}

/// Brings the window back, on the given page when there is one.
pub fn show_window(app: &AppHandle, page: Option<&str>) {
    #[cfg(target_os = "macos")]
    LEAVES.store(false, Ordering::Relaxed);
    let Some(window) = app.get_webview_window("main") else { return };
    if let Some(page) = page {
        let page = serde_json::Value::from(page);
        let _ = window.eval(format!("location.hash = {page}"));
    }
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn open_video(app: &AppHandle, id: &str) {
    show_window(app, is_id(id).then(|| format!("v/{id}")).as_deref());
}

/// Handles a click on this menu. Quitting and updating belong to the caller, so their ids are left alone.
pub fn clicked(app: &AppHandle, id: &str) {
    match id {
        "open" => show_window(app, None),
        "new" => show_window(app, Some("")),
        "settings" => show_window(app, Some("settings")),
        _ => {
            if let Some(video) = id.strip_prefix("video:") {
                open_video(app, video);
            }
        }
    }
}

fn icon(app: &AppHandle) -> tauri::Result<TrayIcon> {
    TrayIconBuilder::with_id(ID)
        .icon(Image::from_bytes(ICON)?)
        .icon_as_template(cfg!(target_os = "macos"))
        .tooltip("TakeWorks")
        .show_menu_on_left_click(true)
        .build(app)
}

/// Watches the videos until the app quits.
pub fn start(app: AppHandle, origin: String, client: reqwest::Client, wishes: impl Fn() -> Wishes + Send + 'static) {
    tokio::spawn(async move {
        let (mut running, mut shown): (HashSet<String>, _) = (HashSet::new(), None);
        loop {
            let videos: Option<Vec<Video>> = async {
                let answer = client.get(format!("{origin}/api/videos")).timeout(LOOK_EVERY).send().await.ok()?;
                serde_json::from_slice(&answer.bytes().await.ok()?).ok()
            }
            .await;
            // no answer means the server is busy or restarting: keep what is shown, so nothing is reported by mistake
            if let Some(videos) = videos {
                let wishes = wishes();
                notify(&app, &running, &videos, wishes.vietnamese);
                running = videos.iter().filter(|v| v.running).map(|v| v.id.clone()).collect();
                if let Err(e) = draw(&app, &mut shown, &videos, &wishes) {
                    takeworks_video::diagnostic!("menu bar: {e}");
                }
            }
            tokio::time::sleep(LOOK_EVERY).await;
        }
    });
}

static VISIBLE: AtomicBool = AtomicBool::new(false);

/// Whether the user can see the icon right now.
pub fn is_visible(app: &AppHandle) -> bool {
    VISIBLE.load(Ordering::Relaxed) && app.tray_by_id(ID).is_some()
}

type Shown = Option<(Vec<Option<Line>>, Option<String>)>;

/// The icon is hidden, never dropped: macOS lets only the main thread take it apart, and this runs on another one.
fn draw(app: &AppHandle, shown: &mut Shown, videos: &[Video], wishes: &Wishes) -> tauri::Result<()> {
    VISIBLE.store(wishes.visible, Ordering::Relaxed);
    if !wishes.visible {
        if let Some(tray) = app.tray_by_id(ID) {
            tray.set_visible(false)?;
        }
        *shown = None;
        return Ok(());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let active: Vec<&Video> = videos.iter().filter(|v| v.running).collect();
    let next = (lines(videos, wishes), title(&active, now, wishes.vietnamese));
    let tray = match app.tray_by_id(ID) {
        Some(tray) => tray,
        None => icon(app)?,
    };
    if shown.is_none() {
        tray.set_visible(true)?;
    }
    if shown.as_ref().is_none_or(|s| s.0 != next.0) {
        tray.set_menu(Some(build_menu(app, &next.0)?))?;
    }
    if shown.as_ref().is_none_or(|s| s.1 != next.1) {
        tray.set_title(next.1.as_deref())?;
    }
    *shown = Some(next);
    Ok(())
}

/// Tells the user how a video ended, unless they are looking at the app.
fn notify(app: &AppHandle, before: &HashSet<String>, videos: &[Video], vietnamese: bool) {
    #[cfg(target_os = "macos")]
    {
        if videos.iter().any(|v| v.running) && before.is_empty() {
            crate::notifications::ask_permission();
        }
        let looking = app
            .get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
        if looking {
            return;
        }
        for (video, outcome) in just_stopped(before, videos) {
            let title = match (outcome, vietnamese) {
                (Outcome::Done, false) => "Your video is ready",
                (Outcome::Done, true) => "Video đã xong",
                (Outcome::Waiting, false) => "A video is waiting for you",
                (Outcome::Waiting, true) => "Video đang chờ bạn",
                (Outcome::Stuck, false) => "A video got stuck",
                (Outcome::Stuck, true) => "Video bị kẹt",
            };
            crate::notifications::show(&video.id, title, &video.name);
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, before, videos, vietnamese);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn videos(json: &str) -> Vec<Video> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn reports_each_ending_once_and_only_for_videos_that_were_running() {
        let now = videos(
            r#"[{"id": "a", "name": "A", "done": true, "waiting": null, "error": null},
                {"id": "b", "name": "B", "waiting": "choose", "done": false},
                {"id": "c", "name": "C", "error": "no network", "done": true},
                {"id": "stopped", "name": "D"}, {"id": "old", "name": "E", "done": true},
                {"id": "still", "name": "F", "running": true}]"#,
        );
        let before = ["a", "b", "c", "stopped", "still"].map(String::from).into();
        let got: Vec<_> = just_stopped(&before, &now).into_iter().map(|(v, o)| (v.id.as_str(), o)).collect();
        assert_eq!(got, [("a", Outcome::Done), ("b", Outcome::Waiting), ("c", Outcome::Stuck)]);
        assert!(just_stopped(&HashSet::new(), &now).is_empty());
    }

    #[test]
    fn the_title_stays_short() {
        let all = videos(
            r#"[{"id": "a", "running": true, "current": "visuals", "started": 1000.5}, {"id": "b", "running": true}]"#,
        );
        let all: Vec<&Video> = all.iter().collect();
        assert_eq!(title(&[], 0.0, false), None);
        assert_eq!(title(&all[..1], 1010.0, false).unwrap(), "Drawing");
        assert_eq!(title(&all[..1], 1190.0, false).unwrap(), "3 min");
        assert_eq!(title(&all, 1190.0, false).unwrap(), "2 videos");
    }

    #[test]
    fn the_menu_lists_running_videos_first_and_an_update_when_there_is_one() {
        let list = videos(r#"[{"id": "a", "name": "Old"}, {"id": "b", "name": "New", "running": true}]"#);
        let ids =
            |w: &Wishes| lines(&list, w).into_iter().flatten().filter_map(|(id, _)| id).collect::<Vec<_>>().join(" ");
        assert_eq!(ids(&Wishes::default()), "video:b video:a new open settings report-problem exit");
        let update = Wishes { update: Some("0.2.0".into()), ..Wishes::default() };
        assert_eq!(ids(&update), "video:b video:a update new open settings report-problem exit");
        assert!(is_id("v-4bb4") && !is_id("a'b") && !is_id(""));
    }
}
