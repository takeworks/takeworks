#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! TakeWorks: the app window and web gateway. `takeworks --server-only` runs without a window.
mod agent_api;
mod api_key;
mod commands;
mod community;
mod folders;
mod gateway;
mod host;
mod mcp_client;
mod mcp_server;
mod menu_bar;
#[cfg(target_os = "macos")]
mod notifications;
mod problem;
mod quota;
mod save_dialog;
mod screen;
mod search_path;
mod storage;
mod system;
mod template_work;
mod updates;
mod upload;
mod usage;
mod videos;
mod voices;

use std::sync::Arc;
#[cfg(target_os = "macos")]
use tauri::menu::{HELP_SUBMENU_ID, Menu, MenuItem, MenuItemKind, PredefinedMenuItem};
use tauri::{AppHandle, Manager, RunEvent, WebviewUrl, WebviewWindowBuilder, WindowEvent, webview::NewWindowResponse};

fn port() -> u16 {
    std::env::var("PORT").ok().and_then(|x| x.parse().ok()).unwrap_or(4870)
}

/// Open the web gateway. If another TakeWorks is already running on the port, share it instead of opening another.
async fn start_server() -> Result<String, String> {
    let port = port();
    let origin = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(n) => n,
        Err(_) => {
            let answer = client
                .get(format!("{origin}/"))
                .send()
                .await
                .map_err(|_| format!("Another program is using port {port}"))?;
            return if answer.text().await.is_ok_and(|t| t.contains("TakeWorks")) {
                Ok(origin)
            } else {
                Err(format!("Another program is using port {port}"))
            };
        }
    };
    let folders = folders::Folders::from_env();
    folders.create().map_err(|e| format!("Could not create the TakeWorks folder: {e}"))?;
    let library =
        Arc::new(takeworks_library::Library::new(&folders.skills, &folders.library).with_community(&folders.community));
    if let Err(problem) = library.move_older_skills() {
        takeworks_video::diagnostic!("could not move older skills: {problem}");
    }
    let events = takeworks_pipeline::Events::default();
    let config_dir = folders::config_dir();
    takeworks_pipeline::bring_folders(&folders.library, &folders.community, &config_dir, &folders.voices);
    let settings = Arc::new(takeworks_settings::SettingsFile::new(config_dir.join("settings.json")));
    let search_path = search_path::folders();
    let agents = takeworks_agent::Agents::new(search_path.clone(), config_dir.join("model.json"), client.clone());
    let agents = Arc::new(agents);
    takeworks_pipeline::clear_old_drafts(&folders.library, &config_dir);
    let mcp = Arc::new(mcp_client::Mcp::open(config_dir.join("mcp.json")));
    let videos = takeworks_video::Videos::new(&folders.videos);
    let kits = folders.assets.join("kits");
    let recognizer = takeworks_speech::Recognizer::new(folders.hearing.clone());
    let camera = takeworks_pipeline::Camera { tools: folders.tools.clone(), sources: folders.assets.clone() };
    let narrator = takeworks_narration::Narrator {
        recognizer: recognizer.clone(),
        packs: Arc::new(takeworks_narration::Packs::new(folders.voices.clone(), folders.workshop.clone())),
        program: folders.program("takeworks-voice"),
        eleven: takeworks_narration::ElevenLabs::new(folders::test_address()).map_err(|e| e.to_string())?,
    };
    let voices = voices::Voices::new(narrator.clone(), camera.clone(), settings.clone(), config_dir.join("keys.json"));
    let host = host::AppHost { mcp: mcp.clone(), voices: voices.clone() };
    let desk = Arc::new(takeworks_pipeline::Desk {
        library: library.clone(),
        videos: videos.clone(),
        crew: Arc::new(takeworks_pipeline::Crew {
            settings: settings.clone(),
            agents: agents.clone(),
            search_path,
            helper: folders.program("takeworks-helper"),
        }),
        reader: Arc::new(takeworks_sources::YtDlp::new(folders.fetched.join("yt-dlp"))),
        recognizer,
        camera,
        narrator,
        productions: Arc::new(takeworks_pipeline::Productions::open(videos, events)),
        web: Default::default(),
        imagery: Arc::new(takeworks_sources::Imagery::new(folders.library.join("satellite"), kits.join("globe"))),
        places: takeworks_pipeline::Places { assets: folders.assets.clone(), kits },
        host: Arc::new(host),
        recording: Default::default(),
    });
    desk.resume_copies();
    let mcp_server = mcp_server::open(client.clone(), port, folders.videos.to_string_lossy().into_owned());
    let c = Arc::new(gateway::Gateway {
        community: community::Site::new(&config_dir),
        mcp,
        mcp_server,
        library,
        settings,
        agents,
        desk,
        template_jobs: Default::default(),
        folders,
        origin: origin.clone(),
        port,
        voices,
        quota: quota::Quota::open(config_dir.join("quota.json")),
        setup: takeworks_agent::Setup::new(search_path::folders(), client.clone()),
        client,
    });
    let _ = GATEWAY.set(c.clone());
    tokio::spawn(commands::warm_up(c.clone()));
    tokio::spawn(community::keep_up(c.clone()));
    tokio::spawn(screen::rescue(c.clone()));
    let server = tokio::spawn(async move { axum::serve(listener, gateway::router(c)).await });
    let _ = SERVER.set(server.abort_handle());
    Ok(origin)
}

static GATEWAY: std::sync::OnceLock<Arc<gateway::Gateway>> = std::sync::OnceLock::new();

static SERVER: std::sync::OnceLock<tokio::task::AbortHandle> = std::sync::OnceLock::new();

async fn shut_down() {
    screen::finish().await;
    // let go of the port first: after an update the new version starts while this one is still leaving
    if let Some(server) = SERVER.get() {
        server.abort();
    }
    if let Some(c) = GATEWAY.get() {
        c.setup.close();
        c.voices.close();
        c.mcp.close().await;
    }
}

/// External links open in the user's browser, not inside the app.
fn open_external(u: &tauri::Url) {
    if matches!(u.scheme(), "http" | "https") {
        system::open_link(u.as_str());
    }
}

/// Whether a video is in progress. If the server cannot be asked, assume not, so the app can still quit.
async fn is_working() -> bool {
    let query = async {
        let client = reqwest::Client::builder().no_proxy().build().ok()?;
        let body =
            client.get(format!("http://127.0.0.1:{}/api/videos", port())).send().await.ok()?.bytes().await.ok()?;
        Some(any_running(&body))
    };
    tokio::time::timeout(std::time::Duration::from_secs(2), query).await.ok().flatten().unwrap_or(false)
}

fn any_running(videos: &[u8]) -> bool {
    let list: serde_json::Value = serde_json::from_slice(videos).unwrap_or_default();
    list.as_array().is_some_and(|l| l.iter().any(|v| v["running"] == true))
}

/// Cmd Q: if a video is in progress, ask first.
async fn confirm_quit(a: AppHandle) {
    if is_working().await && !system::quit_anyway().await {
        return;
    }
    a.exit(0);
}

/// The links in the Help menu. Nothing means a line between two groups. The short ones are set on the website, in `_redirects`.
#[cfg(target_os = "macos")]
const HELP: [Option<(&str, &str)>; 6] = [
    Some(("TakeWorks Website", "https://takeworks.app")),
    Some(("Get Help on Discord", "https://takeworks.app/link/discord")),
    Some(("Report a problem", "report-problem")),
    Some(("Follow TakeWorks on X", "https://takeworks.app/link/x")),
    None,
    Some(("Developer: howznguyen", "https://howznguyen.dev")),
];

/// The standard macOS menu with Settings, updates and help links, and a quit item that asks.
#[cfg(target_os = "macos")]
fn menu(a: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let m = Menu::default(a)?;
    if let Some(MenuItemKind::Submenu(app)) = m.items()?.first() {
        if let Some(last) = app.items()?.len().checked_sub(1) {
            app.remove_at(last)?;
        }
        // right under About, where Mac apps keep them
        app.insert(&MenuItem::with_id(a, "check-update", "Check for Updates…", true, None::<&str>)?, 1)?;
        app.insert(&PredefinedMenuItem::separator(a)?, 2)?;
        app.insert(&MenuItem::with_id(a, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?, 3)?;
        app.append(&MenuItem::with_id(a, "exit", "Quit TakeWorks", true, Some("CmdOrCtrl+Q"))?)?;
    }
    if let Some(MenuItemKind::Submenu(help)) = m.get(HELP_SUBMENU_ID) {
        for (i, link) in HELP.iter().enumerate() {
            match link {
                Some((name, "report-problem")) => {
                    help.append(&MenuItem::with_id(a, "report-problem", name, true, None::<&str>)?)?
                }
                Some((name, _)) => {
                    help.append(&MenuItem::with_id(a, format!("help:{i}"), name, true, None::<&str>)?)?
                }
                None => help.append(&PredefinedMenuItem::separator(a)?)?,
            }
        }
    }
    Ok(m)
}

fn main() {
    if std::env::args().nth(1).is_some_and(|a| a == "--agent-api") {
        std::process::exit(agent_api::run_stdin());
    }
    takeworks_video::diagnostics::start(folders::Folders::from_env().library.with_file_name("diagnostics"));
    search_path::adopt(&folders::Folders::from_env().tools);
    let runtime = tokio::runtime::Runtime::new().expect("tokio");
    if std::env::args().any(|a| a == "--server-only") {
        runtime.block_on(async {
            match start_server().await {
                Ok(u) => {
                    println!("TakeWorks: {u}");
                    system::asked_to_stop().await;
                    shut_down().await;
                }
                Err(e) => {
                    takeworks_video::diagnostic!("{e}");
                    std::process::exit(1)
                }
            }
        });
        return;
    }
    tauri::async_runtime::set(runtime.handle().clone());
    let builder = tauri::Builder::default().plugin(tauri_plugin_updater::Builder::new().build());
    #[cfg(target_os = "macos")]
    let builder = builder.menu(menu);
    builder
        .on_menu_event(|a, e| match e.id().as_ref() {
            "exit" => drop(tauri::async_runtime::spawn(confirm_quit(a.clone()))),
            "update" => drop(tauri::async_runtime::spawn(updates::install())),
            "report-problem" => {
                menu_bar::show_window(a, None);
                if let Some(window) = a.get_webview_window("main") {
                    let _ = window.eval("window.dispatchEvent(new Event('takeworks-report'))");
                }
            }
            "check-update" => {
                updates::check();
                menu_bar::show_window(a, Some("settings/about"));
            }
            #[cfg(target_os = "macos")]
            id if id.starts_with("help:") => {
                let link = id[5..].parse::<usize>().ok().and_then(|i| HELP.get(i).copied().flatten());
                if let Some((_, address)) = link {
                    system::open_link(address);
                }
            }
            id => menu_bar::clicked(a, id),
        })
        .setup(move |app| {
            let a = app.handle().clone();
            #[cfg(target_os = "macos")]
            {
                let a = a.clone();
                notifications::start(move |video| menu_bar::open_video(&a, &video));
            }
            tauri::async_runtime::spawn(async move {
                let u = match start_server().await {
                    Ok(u) => u,
                    Err(e) => {
                        system::alert(&e);
                        return a.exit(1);
                    }
                };
                let config_dir = tauri::Url::parse(&u).unwrap();
                let home_origin = config_dir.origin();
                let window = WebviewWindowBuilder::new(&a, "main", WebviewUrl::External(config_dir))
                    .title("TakeWorks")
                    .inner_size(1360.0, 880.0)
                    .min_inner_size(380.0, 560.0)
                    .disable_drag_drop_handler() // to drag images and recordings into the message box like on the web
                    .on_navigation(move |u| {
                        u.origin() == home_origin || matches!(u.scheme(), "about" | "blob" | "data") || {
                            open_external(u);
                            false
                        }
                    })
                    .on_new_window(|u, _| {
                        open_external(&u);
                        NewWindowResponse::Deny
                    });
                // the three macOS buttons sit on the same row as the collapse button, there is no separate title bar
                #[cfg(target_os = "macos")]
                let window = window
                    .title_bar_style(tauri::TitleBarStyle::Overlay)
                    .hidden_title(true)
                    .traffic_light_position(tauri::LogicalPosition::new(18.0, 28.0))
                    .initialization_script("document.documentElement?.classList.add('mac')");
                let w = window.build();
                save_dialog::ready(a.clone());
                if let Some(c) = GATEWAY.get().cloned() {
                    let settings = c.clone();
                    menu_bar::start(a.clone(), c.origin.clone(), c.client.clone(), move || {
                        let s = settings.settings.read().unwrap_or_default();
                        menu_bar::Wishes {
                            visible: s.shows_in_menu_bar(),
                            vietnamese: s.language == takeworks_settings::Language::Vietnamese,
                            update: updates::ready_version(),
                        }
                    });
                    tokio::spawn(usage::keep_counting(c.clone()));
                    updates::start(a.clone(), move || c.settings.read().is_ok_and(|s| s.updates_itself()));
                }
                if let Err(e) = w {
                    takeworks_video::diagnostic!("{e}");
                    a.exit(1);
                }
            });
            Ok(())
        })
        // Closing the window lets the agent keep working, clicking the Dock icon shows it again. Only Cmd Q quits completely.
        .on_window_event(|w, e| {
            if w.label() != "main" {
                return;
            }
            if let WindowEvent::CloseRequested { api, .. } = e {
                api.prevent_close();
                // without the icon in the tray there would be no way back to a hidden window
                if cfg!(not(target_os = "macos")) && !menu_bar::is_visible(w.app_handle()) {
                    drop(tauri::async_runtime::spawn(confirm_quit(w.app_handle().clone())));
                    return;
                }
                menu_bar::hide_window(w);
                if let Some(t) = w.app_handle().get_webview_window("main") {
                    let _ = t.eval("dispatchEvent(new Event('hide-window'))"); // otherwise the sound keeps playing in the background
                }
            }
        })
        .build(tauri::generate_context!())
        .expect("tauri")
        .run(move |_app, e| match e {
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => {
                menu_bar::show_window(_app, None);
            }
            RunEvent::Exit => runtime.block_on(shut_down()),
            _ => {}
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn quitting_asks_only_while_a_video_runs() {
        assert!(super::any_running(br#"[{"running": false}, {"running": true}]"#));
        assert!(!super::any_running(br#"[{"running": false}]"#) && !super::any_running(b"not json"));
    }
}
