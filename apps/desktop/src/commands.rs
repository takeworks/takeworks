//! Commands that change the library or the settings. Each one saves through a crate, then tells every open window.
use std::sync::Arc;

use axum::{
    extract::Request,
    http::{Method, StatusCode},
    response::Response,
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_agent::Work;
use takeworks_library::{FootageEdit, Library, MAX_FOOTAGE_BYTES, ProjectEdit, StyleEdit, TemplateEdit, is_footage};
use takeworks_pipeline::active_agent;
use takeworks_settings::{AgentId, Effort, Language, Settings, SettingsFile};

use crate::{
    gateway::{Gateway, json_response},
    template_work, upload,
};

/// Free space kept on the disk after storing a file.
pub const SPARE_BYTES: u64 = 2 << 30;
const MAX_COMMAND_BYTES: usize = 1 << 20;

/// Why a command did not happen, in words for the user.
#[derive(Debug)]
pub struct Refusal(pub StatusCode, pub String);
pub type Reply = Result<Value, Refusal>;

impl From<takeworks_library::Error> for Refusal {
    fn from(e: takeworks_library::Error) -> Self {
        use takeworks_library::Error::{Damaged, Io};
        let status =
            if matches!(e, Io(_) | Damaged(_)) { StatusCode::INTERNAL_SERVER_ERROR } else { StatusCode::CONFLICT };
        Self(status, e.to_string())
    }
}

impl From<takeworks_settings::Error> for Refusal {
    fn from(e: takeworks_settings::Error) -> Self {
        Self(StatusCode::CONFLICT, e.to_string())
    }
}

pub fn refuse(message: impl Into<String>) -> Refusal {
    Refusal(StatusCode::CONFLICT, message.into())
}

pub fn bad_request() -> Refusal {
    Refusal(StatusCode::BAD_REQUEST, "The request could not be read".into())
}

/// Answers a command, or hands the request back when it belongs to another part.
#[allow(clippy::result_large_err, reason = "the error is the untouched request, used right away")]
pub async fn handle(c: &Arc<Gateway>, r: Request) -> Result<Response, Request> {
    let path = r.uri().path().trim_matches('/').to_owned();
    let path: Vec<&str> = path.split('/').collect();
    if *r.method() != Method::POST || path.first() != Some(&"api") {
        return Err(r);
    }
    let known = matches!(
        path[1..],
        ["projects"
            | "style"
            | "music-drop"
            | "templates"
            | "chat-output"
            | "template-jobs"
            | "template-file"
            | "footage"
            | "footage-edit"
            | "footage-folders"
            | "screen"
            | "problem"
            | "settings"
            | "welcome"
            | "storage"
            | "agent-setup"
            | "setup"
            | "in-use"
            | "community"]
    );
    if !known {
        return Err(r);
    }
    if r.headers().get("x-sk").is_none_or(|x| x != "1") {
        return Ok(answer(Err(Refusal(StatusCode::FORBIDDEN, "Not allowed".into()))));
    }
    if path[1] == "footage" {
        return Ok(answer(add_footage(c, r).await));
    }
    if path[1] == "template-file" {
        return Ok(answer(template_work::upload(c, r).await));
    }
    let Ok(bytes) = axum::body::to_bytes(r.into_body(), MAX_COMMAND_BYTES).await else {
        return Ok(answer(Err(bad_request())));
    };
    let Ok(input) = serde_json::from_slice::<Value>(if bytes.is_empty() { b"{}" } else { &bytes }) else {
        return Ok(answer(Err(bad_request())));
    };
    Ok(answer(match path[1] {
        "problem" => crate::problem::handle(c, input).await,
        "projects" => projects(c, input).await,
        "style" => style(c, input).await,
        "music-drop" => music_drop(c, input).await,
        "templates" if has(&input, "review") => {
            template_work::draft(c, input["review"].as_str().unwrap_or_default().to_owned()).await
        }
        "templates" if has(&input, "from_video") => template_work::save_video(c, input).await,
        "templates" => templates(c, input).await,
        "chat-output" => Ok(c
            .desk
            .chat_output(input["text"].as_str().unwrap_or_default(), input["open"].as_str().unwrap_or_default())
            .await),
        "template-jobs" => template_work::jobs(c, input).await,
        "footage-edit" => edit_footage(c, input).await,
        "footage-folders" => change_folders(c, input).await,
        "screen" => crate::screen::change(c, input).await,
        "settings" => change_settings(c, input).await,
        "community" => crate::community::act(c, input).await,
        "agent-setup" => set_up_agent(c, input),
        "setup" => c.voices.install(input),
        "in-use" => {
            crate::usage::touched();
            Ok(json!({}))
        }
        "storage" => {
            crate::storage::show(&c.folders, input["show"].as_str());
            Ok(json!({}))
        }
        _ => update_settings(c, |s| {
            s.welcomed = true;
            Ok(())
        })
        .await
        .map(|_| json!({})),
    }))
}

/// The JSON of a request. Nothing counts as an empty object.
pub async fn read_input(r: Request) -> Reply {
    let bytes = axum::body::to_bytes(r.into_body(), MAX_COMMAND_BYTES).await.map_err(|_| bad_request())?;
    serde_json::from_slice(if bytes.is_empty() { b"{}" } else { &bytes }).map_err(|_| bad_request())
}

fn has(input: &Value, key: &str) -> bool {
    input[key].as_str().is_some_and(|x| !x.is_empty())
}

pub fn answer(reply: Reply) -> Response {
    match reply {
        Ok(v) => json_response(&v),
        Err(Refusal(status, message)) => {
            let mut r = json_response(&json!({"error": message}));
            *r.status_mut() = status;
            r
        }
    }
}

fn read<T: for<'a> Deserialize<'a>>(input: Value) -> Result<T, Refusal> {
    serde_json::from_value(input).map_err(|_| bad_request())
}

/// Library work waits for the disk, so it runs on a thread that may.
pub async fn with_library<T: Send + 'static>(
    c: &Gateway,
    work: impl FnOnce(&Library) -> Result<T, Refusal> + Send + 'static,
) -> Result<T, Refusal> {
    let library = c.library.clone();
    tokio::task::spawn_blocking(move || work(&library))
        .await
        .unwrap_or_else(|_| Err(Refusal(StatusCode::INTERNAL_SERVER_ERROR, "The library stopped unexpectedly".into())))
}

fn to_json(value: impl serde::Serialize) -> Reply {
    serde_json::to_value(value).map_err(|e| Refusal(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

async fn projects(c: &Gateway, input: Value) -> Reply {
    if input["remove"] == true {
        let id = input["id"].as_str().unwrap_or_default().to_owned();
        let gone = id.clone();
        let left = with_library(c, move |l| {
            l.remove_project(&gone)?;
            l.release_footage(&format!("project:{gone}"))?;
            to_json(l.projects()?)
        });
        let left = left.await?;
        c.desk.productions.leave_project(&id);
        c.tell(json!({"projects": 1}));
        c.tell(json!({"footage": 1}));
        return Ok(json!({"id": id, "ds": left}));
    }
    let edit: ProjectEdit = read(input)?;
    let (voices, runtime) = (c.voices.clone(), tokio::runtime::Handle::current());
    let saved = with_library(c, move |l| {
        let project = l.save_project::<Refusal>(&edit, || runtime.block_on(voices.names()))?;
        Ok(json!({"id": project.id, "ds": to_json(l.projects()?)?}))
    });
    let saved = saved.await?;
    c.tell(json!({"projects": 1}));
    Ok(saved)
}

async fn style(c: &Gateway, input: Value) -> Reply {
    let edit: StyleEdit = read(input)?;
    let style = with_library(c, move |l| to_json(l.edit_shared_style(&edit)?)).await?;
    c.tell(json!({"projects": 1}));
    Ok(style)
}

async fn music_drop(c: &Gateway, input: Value) -> Reply {
    let (Some(code), Some(time)) = (input["code"].as_str().map(str::to_owned), input["drop_at"].as_f64()) else {
        return Err(bad_request());
    };
    with_library(c, move |l| to_json(l.set_drop(&code, time)?)).await
}

async fn templates(c: &Gateway, input: Value) -> Reply {
    let text = |key: &str| input[key].as_str().filter(|x| !x.is_empty()).map(str::to_owned);
    let (copy, remove, slug) = (text("copy"), input["remove"] == true, text("slug").unwrap_or_default());
    let in_english = c.settings.read()?.language == Language::English;
    if input["add"] == true || input["save"] == true {
        let title = match (input["add"] == true, in_english) {
            (true, true) => "Choose a skill folder",
            (true, false) => "Chọn thư mục skill",
            (false, true) => "Where to save the skill folder",
            (false, false) => "Lưu thư mục skill ở đâu",
        };
        // the path only ever comes from the system panel
        let chosen = crate::save_dialog::ask_folders(title, false).await;
        let chosen = chosen.ok_or_else(|| refuse("Folders can only be chosen in the TakeWorks window"))?;
        let Some(folder) = chosen.into_iter().next() else { return Ok(json!({"cancelled": true})) };
        let is_new = input["add"] == true;
        return with_library(c, move |l| {
            if is_new {
                let slug = l.add_skill_folder(&folder)?;
                Ok(json!({"slug": slug, "ds": to_json(l.templates()?)?}))
            } else {
                Ok(json!({"path": l.save_skill_folder(&slug, &folder)?.to_string_lossy()}))
            }
        })
        .await;
    }
    let edit: TemplateEdit = if copy.is_some() || remove { TemplateEdit::default() } else { read(input)? };
    with_library(c, move |l| {
        let slug = match copy {
            _ if remove => l.remove_template(&slug).map(|()| slug)?,
            Some(from) => l.copy_template(&from, in_english)?,
            None => l.save_template(&edit)?,
        };
        Ok(json!({"slug": slug, "ds": to_json(l.templates()?)?}))
    })
    .await
}

/// A file may go to every project, to a project that exists, or to a video that exists.
async fn check_scope(c: &Gateway, scope: &str) -> Result<(), Refusal> {
    let exists = match scope.split_once(':') {
        None => scope == "all",
        Some(("project", id)) => {
            let id = id.to_owned();
            with_library(c, move |l| Ok(l.project(&id)?.is_some())).await?
        }
        Some(("video", id)) => c.has_video(id),
        Some(_) => false,
    };
    if exists { Ok(()) } else { Err(takeworks_library::Error::BadScope.into()) }
}

async fn edit_footage(c: &Gateway, input: Value) -> Reply {
    let id = input["id"].as_str().unwrap_or_default().to_owned();
    let remove = input["remove"] == true;
    let edit: FootageEdit = read(input)?;
    if let Some(scope) = &edit.scope {
        check_scope(c, scope).await?;
    }
    let list = with_library(c, move |l| {
        if remove {
            l.remove_footage(&id)?
        } else {
            l.edit_footage(&id, &edit).map(drop)?
        }
        to_json(l.footage()?)
    });
    let list = list.await?;
    c.tell(json!({"footage": 1}));
    Ok(list)
}

/// Links folders, chooses one again, moves it to another level or forgets it. The answer is every linked folder.
///
/// A path only ever comes from the panel of the system, so no page can make the app read a folder.
async fn change_folders(c: &Gateway, input: Value) -> Reply {
    let id = input["id"].as_str().unwrap_or_default().to_owned();
    let scope = input["scope"].as_str().map(str::to_owned);
    if let Some(scope) = &scope {
        check_scope(c, scope).await?;
    }
    if input["choose"] == true {
        let title =
            if c.settings.read()?.language == Language::English { "Link a folder" } else { "Liên kết thư mục" };
        let chosen = crate::save_dialog::ask_folders(title, id.is_empty()).await;
        let chosen = chosen.ok_or_else(|| refuse("Folders can only be linked in the TakeWorks window"))?;
        with_library(c, move |l| {
            for path in chosen {
                if id.is_empty() {
                    l.link_folder(&path, scope.as_deref().unwrap_or("all"))?;
                } else {
                    l.relink_folder(&id, &path)?;
                }
            }
            Ok(())
        })
        .await?;
    } else if input["remove"] == true {
        with_library(c, move |l| Ok(l.unlink_folder(&id)?)).await?;
    } else {
        let scope = scope.ok_or_else(bad_request)?;
        with_library(c, move |l| Ok(l.move_folder(&id, &scope).map(drop)?)).await?;
    }
    c.tell(json!({"footage": 1}));
    with_library(c, |l| to_json(l.folder_views()?)).await
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct NewFootage {
    name: String,
    scope: String,
    credit: String,
    source: String,
}

/// A clip, picture or song sent as the request body. It never sits in memory as a whole.
async fn add_footage(c: &Gateway, r: Request) -> Reply {
    let (head, body) = r.into_parts();
    let mut body = body.into_data_stream();
    let result = store_footage(c, &head, &mut body).await;
    if result.is_err() {
        // read what is still on its way: closing early cuts the connection and the message never arrives
        while let Some(Ok(_)) = body.next().await {}
    }
    let added = result?;
    c.tell(json!({"footage": 1}));
    Ok(added)
}

async fn store_footage(c: &Gateway, head: &axum::http::request::Parts, body: &mut axum::body::BodyDataStream) -> Reply {
    use takeworks_library::Error::{BadFileSize, UnsupportedFile};
    let new = axum::extract::Query::<NewFootage>::try_from_uri(&head.uri).map_err(|_| bad_request())?.0;
    let scope = if new.scope.is_empty() { "all".to_owned() } else { new.scope };
    check_scope(c, &scope).await?;
    if !is_footage(&new.name) {
        return Err(UnsupportedFile.into());
    }
    let size = upload::size_of(&head.headers).filter(|n| (1..=MAX_FOOTAGE_BYTES).contains(n)).ok_or(BadFileSize)?;
    // next to the library, so storing it later is a free clone
    let incoming = c.folders.library.join("footage/incoming");
    std::fs::create_dir_all(&incoming).map_err(takeworks_library::Error::Io)?;
    if crate::system::free_bytes(&incoming).is_some_and(|free| free < size + SPARE_BYTES) {
        return Err(refuse("This Mac does not have enough free space for the file"));
    }
    let extension = new.name.rsplit('.').next().unwrap_or_default().to_lowercase();
    let temporary = tempfile::Builder::new().suffix(&format!(".{extension}")).tempfile_in(incoming);
    let (file, temporary) = temporary.map_err(takeworks_library::Error::Io)?.into_parts();
    let received = upload::write(body, &mut tokio::fs::File::from_std(file)).await?;
    if received != size {
        return Err(refuse("The upload stopped halfway"));
    }
    with_library(c, move |l| to_json(l.add_download(&temporary, &new.name, &scope, &new.credit, &new.source)?)).await
}

async fn update_settings(
    c: &Gateway,
    change: impl FnOnce(&mut Settings) -> takeworks_settings::Result<()>,
) -> Result<Settings, Refusal> {
    Ok(c.settings.update(change)?)
}

async fn change_settings(c: &Gateway, input: Value) -> Reply {
    if has(&input, "key") {
        c.voices.save_key(input["key"].as_str().unwrap_or_default()).await?;
    } else if let Some(id) = input["agent"].as_str() {
        let agent = AgentId::parse(id).ok_or_else(|| refuse("No such agent"))?;
        if c.desk.productions.is_busy() {
            return Err(refuse("A video is still in progress. Wait for it, then switch agents"));
        }
        // so the first question finds a fresh list of models and prices
        c.agents.models(agent).await;
        update_settings(c, |s| {
            s.agent = Some(agent);
            Ok(())
        })
        .await?;
    } else if let Some(voice) = input["english_voice"].as_str() {
        if !c.voices.names().await?.contains_key(voice) {
            return Err(takeworks_library::Error::UnknownVoice.into());
        }
        update_settings(c, |s| {
            s.english_voice = voice.to_owned();
            Ok(())
        })
        .await?;
    } else if !input["cap"].is_null() {
        let cap = &input["cap"];
        let cap = cap
            .as_f64()
            .or_else(|| cap.as_str()?.trim().parse().ok())
            .ok_or_else(|| refuse("The limit must be a number"))?;
        update_settings(c, |s| s.set_spending_cap(cap)).await?;
    } else if !input["lang"].is_null() {
        let language: Language = read(input["lang"].clone())?;
        update_settings(c, |s| {
            s.language = language;
            Ok(())
        })
        .await?;
    } else if let Some(on) = input["auto_update"].as_bool() {
        update_settings(c, |s| {
            s.auto_update = Some(on);
            Ok(())
        })
        .await?;
    } else if let Some(on) = input["menu_bar"].as_bool() {
        update_settings(c, |s| {
            s.menu_bar = Some(on);
            Ok(())
        })
        .await?;
    } else if let Some(on) = input["count_use"].as_bool() {
        update_settings(c, |s| {
            s.count_use = Some(on);
            Ok(())
        })
        .await?;
    } else if input["models"].is_object() {
        let text = |key: &str| input["models"][key].as_str().unwrap_or_default();
        let agent = AgentId::parse(text("agent")).ok_or_else(|| refuse("No such agent"))?;
        let effort = match text("effort") {
            "" => None,
            id => Some(Effort::parse(id).ok_or_else(bad_request)?),
        };
        update_settings(c, |s| s.choose_model(agent, text("model"), effort)).await?;
    } else {
        return Err(refuse("There is nothing to save"));
    }
    view_settings(c, None).await
}

/// Installs an agent, signs in, hands over the code of a sign-in, or stops.
fn set_up_agent(c: &Gateway, input: Value) -> Reply {
    #[derive(Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Order {
        Start(Work),
        Code(String),
        Stop,
    }
    #[derive(Deserialize)]
    struct Input {
        agent: AgentId,
        order: Order,
    }
    let Input { agent, order } = serde_json::from_value(input).map_err(|_| bad_request())?;
    match order {
        Order::Start(work) => c.setup.start(agent, work),
        Order::Code(code) => c.setup.enter_code(agent, &code),
        Order::Stop => {
            c.setup.stop(agent);
            Ok(())
        }
    }
    .map_err(|e| refuse(e.to_string()))?;
    Ok(json!(c.setup.progress()))
}

/// Everything the settings screen shows. Agents can take seconds to answer, so this tells what they said last.
/// `check` is asked again first.
pub async fn view_settings(c: &Gateway, check: Option<AgentId>) -> Reply {
    let has_api_key = crate::api_key::is_saved();
    let custom = crate::api_key::custom_saved();
    let config = crate::api_key::custom_view();
    let has_key = |agent| if agent == AgentId::Byok { custom } else { has_api_key };
    if let Some(agent) = check {
        c.agents.check(agent, has_key(agent)).await;
    }
    let voices = c.voices.clone();
    let checks = tokio::task::spawn_blocking(move || voices.checks()).await;
    // read last: they may have changed while an agent took its time
    let settings = c.settings.read()?;
    let agents = AgentId::ALL.map(|a| (a, c.agents.known_status(a, has_key(a)), c.agents.known_default_model(a)));
    let checks = checks.unwrap_or_default();
    let active = active_agent(&settings);
    let ready = agents.iter().any(|(a, status, _)| *a == active && status.signed_in)
        && checks.as_array().is_some_and(|l| l.iter().all(|x| x["needs"] != "video" || x["installed"] == true));
    let agents: Vec<Value> = agents
        .into_iter()
        .map(|(a, status, default_model)| {
            let default_model = if a==AgentId::Byok {config["model"].as_str().unwrap_or("BYOK").to_owned()} else {default_model};
            let choice = settings.models.get(&a).cloned().unwrap_or_default();
            json!({"id": a, "name": a.name(), "model": choice.model, "effort": choice.effort.map_or(json!(""), |e| json!(e)),
                "default_model": default_model, "installed": status.installed, "signed_in": status.signed_in, "fix": status.fix,
                "unchecked": status.unchecked})
        })
        .collect();
    Ok(json!({
        "agent": active, "agents": agents, "checks": checks, "has_key": c.voices.key().is_some(),
        "english_voice": c.voices.usual(), "cap": settings.spending_cap.unwrap_or(Settings::DEFAULT_SPENDING_CAP),
        "lang": settings.language, "ready": ready, "auto_update": settings.updates_itself(), "menu_bar": settings.shows_in_menu_bar(),
        "count_use": settings.counts_use(),
    }))
}

/// The first time the app opens: the welcome screen is not done and there is no video yet.
pub fn is_fresh(settings: &SettingsFile, videos: &std::path::Path) -> bool {
    let has_videos = || {
        let folders = std::fs::read_dir(videos).into_iter().flatten().flatten();
        folders.into_iter().any(|d| d.path().join("app.json").is_file())
    };
    !settings.read().is_ok_and(|s| s.welcomed) && !has_videos()
}

/// Asks the chosen agent for its models while the window opens, so the first video uses one that still exists.
pub async fn warm_up(c: Arc<Gateway>) {
    if let Ok(settings) = c.settings.read() {
        c.agents.models(active_agent(&settings)).await;
    }
}
