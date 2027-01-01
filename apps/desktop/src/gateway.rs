//! The app's web gateway: UI, fonts, each video's files.
use axum::{
    Router,
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use std::{
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use takeworks_agent::Agents;
use takeworks_library::Library;
use takeworks_page::edits;
use takeworks_pipeline::{Desk, TemplateJobs};
use takeworks_settings::{AgentId, SettingsFile};
use takeworks_video::Videos;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    commands::{self, Refusal, answer, with_library},
    folders::Folders,
    videos,
    voices::Voices,
};

pub struct Gateway {
    pub folders: Folders,
    pub origin: String,
    pub port: u16,
    pub voices: Voices,
    pub settings: Arc<SettingsFile>,
    pub agents: Arc<Agents>,
    /// What the work on videos and templates needs.
    pub desk: Arc<Desk>,
    pub template_jobs: TemplateJobs,
    pub client: reqwest::Client,
    pub quota: crate::quota::Quota,
    pub setup: takeworks_agent::Setup,
    pub mcp: Arc<crate::mcp_client::Mcp>,
    pub mcp_server: crate::mcp_server::McpService,
    pub library: Arc<Library>,
    pub community: crate::community::Site,
}

pub fn router(c: Arc<Gateway>) -> Router {
    Router::new().fallback(handle).with_state(c)
}

fn error(m: StatusCode, s: &str) -> Response {
    (
        m,
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        format!("{{\"error\": \"{s}\"}}"),
    )
        .into_response()
}

/// Only accepts this machine's own address, so a strange web page cannot borrow a domain name pointing at the app.
fn is_local_host(h: &HeaderMap, port: u16) -> bool {
    h.get(header::HOST)
        .and_then(|x| x.to_str().ok())
        .is_some_and(|x| x == format!("127.0.0.1:{port}") || x == format!("localhost:{port}"))
}

enum File {
    /// Pictures written by the agent: run in an isolated frame, cannot call outside or into the API.
    Isolated(PathBuf),
    /// The page of the video with this id, shown with the edits the user made by hand.
    Page(PathBuf, String),
    Plain(PathBuf),
    Missing,
}

/// Which file the path points to. None: not a file, so the next layer answers.
fn find_file(folders: &Folders, u: &str) -> Option<File> {
    let q: Vec<&str> = u.trim_matches('/').split('/').collect();
    // Strange names (.., absolute paths, empty characters) are blocked before touching the disk
    let odd =
        u.contains('\0') || Path::new(u.trim_matches('/')).components().any(|c| !matches!(c, Component::Normal(_)));
    let (base, f, ok) = match q.as_slice() {
        ["p", _, "web", "board.html"] => return None, // the page while it is being drawn
        ["p", _, "timeline.wav" | "timeline-before.wav" | "text.png"] => return None, // made while it is asked for
        // a font of the app that was just chosen for a text, before the change is saved and the font lies next to the page
        ["p", id, "web", "kit", name]
            if name.ends_with(".ttf") && !odd && !folders.videos.join(id).join("web/kit").join(name).exists() =>
        {
            let fonts = folders.assets.join("page");
            (fonts.clone(), fonts.join(name), folders.videos.join(id).join("app.json").is_file())
        }
        ["p", id, first, ..] => {
            let base = folders.videos.join(id);
            (
                base.clone(),
                // joined once: joining an empty rest leaves a slash at the end, and Windows then finds no file
                base.join(q[2..].join("/")),
                !odd && base.join("app.json").is_file()
                    && (matches!(*first, "web" | "shots" | "listen.m4a") || *first == format!("{id}.mp4")),
            )
        }
        ["dist", rest @ ..] => (folders.ui.clone(), folders.ui.join(rest.join("/")), true),
        // the fonts for words on the picture
        ["fonts", "page", name] if name.ends_with(".ttf") => {
            (folders.assets.join("page"), folders.assets.join("page").join(name), true)
        }
        ["fonts", ..] => (folders.assets.join("fonts"), folders.assets.join(q.join("/")), true),
        ["skills", template, part, image] => {
            // demo images and reference frames: the user's templates first, then the community's, then built-in ones
            let own = folders.library.join("skills");
            let place = |base: &&PathBuf| base.join(template).join(part).join(image);
            let base = [&own, &folders.community, &folders.skills]
                .into_iter()
                .find(|base| !odd && place(base).is_file())
                .unwrap_or(&own);
            (base.clone(), place(&base), takeworks_library::is_template_picture(part, image))
        }
        _ => return None,
    };
    if odd || !ok {
        return Some(File::Missing);
    }
    // canonicalize follows all links, so a file pointing outside the folder is also blocked
    let (Ok(base), Ok(f)) = (base.canonicalize(), f.canonicalize()) else { return Some(File::Missing) };
    if !f.starts_with(&base) || !f.is_file() {
        return Some(File::Missing);
    }
    Some(match q[..] {
        ["p", id, "web", "index.html" | "before.html"] => File::Page(f, id.to_owned()),
        ["p", _, "web", ..] => File::Isolated(f),
        _ => File::Plain(f),
    })
}

async fn handle(State(c): State<Arc<Gateway>>, r: Request) -> Response {
    if !is_local_host(r.headers(), c.port) {
        return error(StatusCode::FORBIDDEN, "Not allowed");
    }
    if matches!(*r.method(), Method::GET | Method::HEAD) {
        let u = percent_encoding::percent_decode_str(r.uri().path()).decode_utf8_lossy().into_owned();
        if u == "/" {
            return send_file(r, c.folders.ui.join("index.html"), "no-store").await;
        }
        match find_file(&c.folders, &u) {
            Some(File::Missing) => return error(StatusCode::NOT_FOUND, "Not found"),
            Some(File::Plain(f)) => return send_file(r, f, "no-cache").await,
            Some(File::Isolated(f)) => return isolate(send_file(r, f, "no-store").await, &c.origin),
            Some(File::Page(f, id)) => return send_page(&c, f, id).await,
            None => {}
        }
        if let ["footage", id, part @ ("file" | "thumb")] = u.trim_matches('/').split('/').collect::<Vec<_>>()[..] {
            return send_footage(&c, id.to_owned(), part == "thumb", r).await;
        }
        if let ["sounds", name] = u.trim_matches('/').split('/').collect::<Vec<_>>()[..] {
            return match c.desk.shipped_sound(name) {
                Some(sound) => send_file(r, sound, "no-cache").await,
                None => error(StatusCode::NOT_FOUND, "Not found"),
            };
        }
        if let ["music", name] = u.trim_matches('/').split('/').collect::<Vec<_>>()[..] {
            return match videos::song_file(&c, name).await {
                Some(song) if song.is_file() => send_file(r, song, "no-cache").await,
                _ => error(StatusCode::NOT_FOUND, "Not found"),
            };
        }
        let range = r.headers().get(header::RANGE).and_then(|range| range.to_str().ok());
        if let Some(t) = native_route(&c, &u, r.uri().query().unwrap_or(""), range).await {
            return t;
        }
    }
    if r.uri().path() == "/mcp" {
        if !c.mcp.server_enabled().await {
            return error(StatusCode::NOT_FOUND, "TakeWorks MCP is off. Turn it on in Settings");
        }
        return match c.mcp_server.clone().oneshot(r).await {
            Ok(t) => t.map(Body::new),
            Err(e) => match e {},
        };
    }
    if *r.method() == Method::POST && r.uri().path() == "/api/save-dialog" {
        return save_dialog(r).await;
    }
    if *r.method() == Method::POST
        && matches!(r.uri().path(), "/api/mcp" | "/api/mcp-call" | "/api/api-key" | "/api/byok")
    {
        return mcp(&c, r).await;
    }
    if *r.method() == Method::POST && r.uri().path() == "/api/update" {
        return update(r).await;
    }
    let r = match commands::handle(&c, r).await {
        Ok(response) => return response,
        Err(r) => r,
    };
    match videos::change(&c, r).await {
        Ok(response) => response,
        Err(_) => error(StatusCode::NOT_FOUND, "Not found"),
    }
}

impl Gateway {
    /// Whether this id names a video.
    pub fn has_video(&self, id: &str) -> bool {
        self.desk.productions.get(id).is_some()
    }

    /// Tells every open window that something changed, such as `{"projects": 1}`.
    pub fn tell(&self, note: serde_json::Value) {
        self.desk.productions.events.send(note);
    }
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|x| x.is_ascii_alphanumeric() || x == '-')
}

/// Asks where to save an export. Needs X-SK like every other command, so a web page cannot open the panel.
async fn save_dialog(r: Request) -> Response {
    if r.headers().get("x-sk").is_none_or(|x| x != "1") {
        return error(StatusCode::FORBIDDEN, "Not allowed");
    }
    let Ok(b) = axum::body::to_bytes(r.into_body(), 1 << 16).await else {
        return error(StatusCode::BAD_REQUEST, "The request is too large");
    };
    let Ok(d) = serde_json::from_slice::<serde_json::Value>(&b) else {
        return error(StatusCode::BAD_REQUEST, "The request could not be read");
    };
    (
        [(header::CONTENT_TYPE, "application/json"), (header::CACHE_CONTROL, "no-store")],
        crate::save_dialog::ask(d["name"].as_str().unwrap_or("")).await.to_string(),
    )
        .into_response()
}

/// `{"action": "check"}` looks for a newer version, `{"action": "install"}` restarts into the downloaded one.
async fn update(r: Request) -> Response {
    if r.headers().get("x-sk").is_none_or(|x| x != "1") {
        return error(StatusCode::FORBIDDEN, "Not allowed");
    }
    let Ok(b) = axum::body::to_bytes(r.into_body(), 1 << 10).await else {
        return error(StatusCode::BAD_REQUEST, "The request is too large");
    };
    let d: serde_json::Value = serde_json::from_slice(&b).unwrap_or_default();
    match d["action"].as_str() {
        Some("check") => crate::updates::check(),
        Some("later") => crate::updates::postpone(),
        Some("install") => {
            if let Err(reason) = crate::updates::install().await {
                return error(StatusCode::CONFLICT, reason);
            }
        }
        _ => return error(StatusCode::BAD_REQUEST, "The request could not be read"),
    }
    json_response(&crate::updates::status())
}

/// MCP settings and external tool calls. Requires X-SK like every other command, so a strange web page cannot send them.
async fn mcp(c: &Gateway, r: Request) -> Response {
    if r.headers().get("x-sk").is_none_or(|x| x != "1") {
        return error(StatusCode::FORBIDDEN, "Not allowed");
    }
    let custom = r.uri().path() == "/api/byok";
    let (calling, is_key) = (r.uri().path() == "/api/mcp-call", r.uri().path() == "/api/api-key");
    let Ok(b) = axum::body::to_bytes(r.into_body(), 1 << 20).await else {
        return error(StatusCode::BAD_REQUEST, "The request is too large");
    };
    let Ok(mut d) = serde_json::from_slice::<serde_json::Value>(&b) else {
        return error(StatusCode::BAD_REQUEST, "The request could not be read");
    };
    let result = if custom {
        if c.desk.productions.is_busy() {
            Err("Wait for the current video before changing BYOK".into())
        } else {
            crate::api_key::update_custom(d).await
        }
    } else if is_key {
        match d["key"].as_str() {
            Some(k) => crate::api_key::set(k).await,
            None if d["remove"] == true => crate::api_key::remove().await,
            None => Err("The request could not be read".into()),
        }
    } else if calling {
        let input = d["input"].take();
        c.mcp
            .call(d["project"].as_str(), d["server"].as_str().unwrap_or(""), d["tool"].as_str().unwrap_or(""), input)
            .await
            .map(|text| serde_json::json!({"text": text}))
    } else {
        c.mcp.update(&d).await
    };
    match result {
        Ok(v) => json_response(&v),
        Err(e) => (StatusCode::CONFLICT, json_response(&serde_json::json!({"error": e}))).into_response(),
    }
}

pub fn json_response(v: &serde_json::Value) -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/json"),
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        v.to_string(),
    )
        .into_response()
}

fn to_json(value: impl serde::Serialize) -> Result<serde_json::Value, Refusal> {
    Ok(serde_json::to_value(value).map_err(takeworks_library::Error::Damaged)?)
}

/// The parts that have fully moved to Rust.
async fn native_route(c: &Gateway, u: &str, query: &str, range: Option<&str>) -> Option<Response> {
    let q: Vec<&str> = u.trim_matches('/').split('/').collect();
    match q.as_slice() {
        ["api", "quota", agent] if query == "last" => Some(json_response(&c.quota.last(agent))),
        ["api", "quota", agent] => Some(match c.quota.query(agent, query == "fresh").await {
            Some(v) => json_response(&v),
            None => error(StatusCode::NOT_FOUND, "No such agent"),
        }),
        ["api", "projects"] => Some(answer(with_library(c, |l| to_json(l.projects()?)).await)),
        ["api", "templates"] => Some(answer(with_library(c, |l| to_json(l.templates()?)).await)),
        ["api", "community"] => Some(answer(crate::community::view(c).await)),
        ["api", "music"] => Some(answer(with_library(c, |l| to_json(l.tracks()?)).await)),
        ["api", "footage"] => Some(answer(with_library(c, |l| to_json(l.footage()?)).await)),
        ["api", "footage-folders"] => Some(answer(
            with_library(c, |l| {
                l.scan_folders()?;
                to_json(l.folder_views()?)
            })
            .await,
        )),
        ["api", "screen"] => Some(json_response(&crate::screen::view(c))),
        ["api", "style"] => Some(answer(with_library(c, |l| to_json(l.shared_style()?)).await)),
        ["api", "setup"] => Some(json_response(&c.voices.progress())),
        ["api", "narrators", item @ ("english" | "vietnamese")] => {
            Some(json_response(&c.voices.narrators(*item == "english").await))
        }
        // Legacy project picker adds the Vietnamese default separately.
        ["api", "voice"] => {
            let is_english = !query.split('&').any(|part| part.starts_with("account="));
            Some(answer(c.voices.list(is_english).await.and_then(to_json)))
        }
        ["api", "settings"] => {
            let check = query.strip_prefix("check=").and_then(AgentId::parse);
            Some(answer(commands::view_settings(c, check).await))
        }
        ["api", "welcome"] => {
            Some(json_response(&serde_json::json!({"fresh": commands::is_fresh(&c.settings, &c.folders.videos)})))
        }
        ["api", "model", agent] => Some(match AgentId::parse(agent) {
            // what it offered last, for the moment it takes to ask
            Some(agent) if query == "last" => answer(to_json(c.agents.last_models(agent))),
            Some(agent) => answer(to_json(c.agents.models(agent).await)),
            None => error(StatusCode::NOT_FOUND, "No such agent"),
        }),
        ["api", "storage"] => {
            let folders = c.folders.clone();
            let seen = tokio::task::spawn_blocking(move || crate::storage::view(&folders)).await;
            Some(json_response(&seen.unwrap_or_default()))
        }
        ["api", "template-jobs"] => Some(answer(to_json(c.template_jobs.progress()))),
        ["api", "agent-setup"] => Some(answer(to_json(c.setup.progress()))),
        ["api", "update"] => Some(json_response(&crate::updates::status())),
        ["api", "byok"] => Some(json_response(&crate::api_key::custom_view())),
        ["api", "api-key"] => Some(json_response(&crate::api_key::view().await)),
        ["api", "mcp"] => Some(json_response(&c.mcp.list().await)),
        ["api", "mcp-wait"] => Some(json_response(&c.mcp.tools_for(Some(query).filter(|x| !x.is_empty())).await)),
        ["api", id, "context"] if is_id(id) => {
            let d = c.folders.videos.join(id);
            let v = tokio::task::spawn_blocking(move || crate::quota::context(&d)).await.ok().flatten();
            Some(json_response(&v.unwrap_or(serde_json::Value::Null)))
        }
        path => videos::show(c, path, query, range).await,
    }
}

/// A stored clip, picture or song, or its small picture. The id is looked up in the library, so it never becomes a path.
async fn send_footage(c: &Gateway, id: String, small: bool, r: Request) -> Response {
    let found = with_library(c, move |l| {
        let all = l.footage()?;
        let found = all.iter().find(|f| f.id == id);
        Ok(found.map(|f| if small { l.drawn_thumbnail(f) } else { Ok(l.footage_file(f)) }).transpose()?)
    })
    .await;
    match found {
        Ok(Some(f)) if f.is_file() => send_file(r, f, "no-cache").await,
        _ => error(StatusCode::NOT_FOUND, "Not found"),
    }
}

async fn send_file(r: Request, f: PathBuf, cache: &'static str) -> Response {
    let mut h = Request::builder().method(r.method().clone()).uri("/");
    if let Some(x) = r.headers().get(header::RANGE) {
        h = h.header(header::RANGE, x);
    }
    let mut t = match ServeFile::new(f).oneshot(h.body(Body::empty()).unwrap()).await {
        Ok(t) => t.into_response(),
        Err(e) => match e {},
    };
    let kind = t.headers().get(header::CONTENT_TYPE).and_then(|x| x.to_str().ok()).unwrap_or("").to_owned();
    if (kind.starts_with("text/") || kind.ends_with("javascript")) && !kind.contains("charset") {
        t.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_str(&format!("{kind}; charset=utf-8")).unwrap());
    }
    t.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    t.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    t
}

/// The page with the user's edits and the script that lets the app steer it.
async fn send_page(c: &Gateway, file: PathBuf, id: String) -> Response {
    let (videos, steering) = (Videos::new(&c.folders.videos), c.folders.assets.join("preview/editor.js"));
    let page = tokio::task::spawn_blocking(move || {
        let page = String::from_utf8_lossy(&std::fs::read(file)?).into_owned();
        let edits = videos.read(&id).map(|video| video.manual_edits).unwrap_or_default();
        let page = edits::attach(&page, &edits, true);
        std::io::Result::Ok(format!("{page}<script>{}</script>", std::fs::read_to_string(steering)?))
    });
    match page.await {
        Ok(Ok(page)) => {
            isolate(([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response(), &c.origin)
        }
        _ => error(StatusCode::NOT_FOUND, "Not found"),
    }
}

/// Drawn by an agent, so it runs in a frame that cannot reach the outside or the app.
pub fn isolate(mut t: Response, g: &str) -> Response {
    let policy = format!(
        "default-src 'none'; script-src 'unsafe-inline' {g}; style-src 'unsafe-inline' {g}; img-src data: blob: {g}; font-src data: {g}; media-src {g}; sandbox allow-scripts"
    );
    let h = t.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_str(&policy).unwrap());
    h.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_root() -> PathBuf {
        let g = std::env::temp_dir().join(format!("tw-{}-{:?}", std::process::id(), std::thread::current().id()));
        for d in [
            "videos/v-a/web",
            "videos/v-b/web",
            "videos/other",
            "apps/ui/dist",
            "assets/fonts",
            "assets/preview",
            "library/skills/a/demo",
            "library/skills/a/reference",
            "library/skills/a/examples",
        ] {
            std::fs::create_dir_all(g.join(d)).unwrap();
        }
        for f in [
            "videos/v-a/app.json",
            "videos/v-a/v-a.mp4",
            "videos/v-a/web/index.html",
            "videos/v-a/web/a.png",
            "videos/v-a/sources.json",
            "videos/other/other.mp4",
            "assets/fonts/a.ttf",
            "apps/ui/dist/app.js",
            "assets/preview/board.js",
            "library/skills/a/demo/1.jpg",
            "library/skills/a/reference/1.jpg",
            "library/skills/a/examples/1.jpg",
            "library/skills/a/demo/12.jpg",
            ".env",
        ] {
            std::fs::write(g.join(f), "x").unwrap();
        }
        #[cfg(unix)]
        let _ = std::os::unix::fs::symlink(g.join(".env"), g.join("videos/v-a/web/link"));
        g
    }

    #[test]
    fn serves_only_allowed_files() {
        let folders = Folders::new(&sample_root(), &sample_root());
        let opens = |u: &str| matches!(find_file(&folders, u), Some(File::Plain(_) | File::Isolated(_)));
        assert!(opens("/p/v-a/v-a.mp4") && opens("/p/v-a/web/a.png") && opens("/fonts/a.ttf") && opens("/dist/app.js"));
        assert!(opens("/skills/a/demo/1.jpg") && opens("/skills/a/reference/1.jpg"));
        for u in [
            "/p/v-a/app.json",
            "/p/v-a/sources.json",
            "/p/other/other.mp4",
            "/p/v-a/web/../app.json",
            "/p/v-a/web/../../../.env",
            "/fonts/../server.py",
            "/dist/../../../.env",
            "/fonts/../../.env",
            "/p/v-a/web/link",
            "/p/../../.env/web",
            "/skills/a/examples/1.jpg",
            "/skills/a/demo/12.jpg",
            "/preview/board.js",
            "/p/v-a/web",
        ] {
            assert!(!opens(u), "{u}");
        }
        assert!(
            find_file(&folders, "/api/ds").is_none()
                && find_file(&folders, "/p/v-a/web/board.html").is_none()
                && matches!(find_file(&folders, "/p/v-a/web/index.html"), Some(File::Page(_, id)) if id == "v-a")
                && matches!(find_file(&folders, "/p/v-a/web/before.html"), Some(File::Missing))
        );
    }

    #[test]
    fn accepts_only_this_host() {
        let tests = |x: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, x.parse().unwrap());
            is_local_host(&h, 4870)
        };
        assert!(tests("127.0.0.1:4870") && tests("localhost:4870"));
        assert!(
            !tests("evil.com")
                && !tests("127.0.0.1:4871")
                && !tests("127.0.0.1:4870.evil.com")
                && !is_local_host(&HeaderMap::new(), 4870)
        );
    }
}
