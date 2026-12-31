//! The community site: gets shared templates and sends the user's own when they ask.
//!
//! Reading needs no account. Nothing here runs until the site has an address.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use axum::http::StatusCode;
use futures_util::{StreamExt, stream};
use reqwest::{Client, RequestBuilder, Response, header};
use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_library::{CommunityTemplate, slug};

use crate::{
    commands::{Refusal, Reply, bad_request, refuse, with_library},
    gateway::Gateway,
    system,
};

/// Where the site lives.
const SITE: &str = "https://account.takeworks.app";
const MOST_LIST_BYTES: usize = 20_000_000;
const MOST_PICTURE_BYTES: usize = 800_000;
const BETWEEN_LOOKS: Duration = Duration::from_secs(60 * 60);
const WAIT: Duration = Duration::from_secs(60);

/// The site and this computer's connection to it.
pub struct Site {
    address: String,
    /// Where the token is kept. It can only send templates, so a private file is enough.
    account: PathBuf,
    web: Client,
    looking: tokio::sync::Mutex<()>,
    joining: Mutex<Joining>,
}

#[derive(Debug, Clone, Default)]
enum Joining {
    #[default]
    No,
    Waiting {
        code: String,
        url: String,
    },
    Failed(String),
}

#[derive(Deserialize)]
struct List {
    templates: Vec<CommunityTemplate>,
}

impl Site {
    /// `TAKEWORKS_COMMUNITY` replaces the address, for tests and development.
    pub fn new(settings: &Path) -> Self {
        let address = std::env::var("TAKEWORKS_COMMUNITY").unwrap_or_else(|_| SITE.into());
        let allowed = address.starts_with("https://") || address.starts_with("http://127.0.0.1:");
        Self {
            address: if allowed { address.trim_end_matches('/').to_owned() } else { String::new() },
            account: settings.join("community-account.json"),
            web: Client::builder()
                .user_agent(concat!("TakeWorks/", env!("CARGO_PKG_VERSION")))
                .connect_timeout(Duration::from_secs(15))
                // a redirect could lead the token somewhere else
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_default(),
            looking: tokio::sync::Mutex::default(),
            joining: Mutex::default(),
        }
    }

    /// Whether there is a site to talk to.
    pub fn is_open(&self) -> bool {
        !self.address.is_empty()
    }

    fn url(&self, path: &str) -> String {
        format!("{}/v1/{path}", self.address)
    }

    fn token(&self) -> Option<String> {
        let saved: Value = serde_json::from_slice(&std::fs::read(&self.account).ok()?).ok()?;
        saved["token"].as_str().map(str::to_owned)
    }

    fn joining(&self) -> std::sync::MutexGuard<'_, Joining> {
        self.joining.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn signed(&self, request: RequestBuilder) -> Result<RequestBuilder, Refusal> {
        Ok(request.bearer_auth(self.token().ok_or_else(|| refuse("Connect to the community first"))?))
    }

    /// The site's answer, or the reason it gives.
    async fn ask(&self, request: RequestBuilder) -> Reply {
        let answer = request.timeout(WAIT).send().await.map_err(|_| no_connection())?;
        let status = answer.status();
        let body: Value = serde_json::from_slice(&read(answer, MOST_LIST_BYTES).await.ok_or_else(no_connection)?)
            .map_err(|_| no_connection())?;
        if status == StatusCode::UNAUTHORIZED {
            let _ = std::fs::remove_file(&self.account);
        }
        if status.is_success() {
            return Ok(body);
        }
        Err(refuse(body["error"].as_str().unwrap_or("The community site did not answer. Try again later")))
    }
}

fn no_connection() -> Refusal {
    Refusal(StatusCode::BAD_GATEWAY, "Can't reach the community site. Check your connection and try again".into())
}

/// The body, or nothing when it is larger than allowed.
async fn read(answer: Response, most: usize) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    let mut parts = answer.bytes_stream();
    while let Some(part) = parts.next().await {
        body.extend_from_slice(&part.ok()?);
        if body.len() > most {
            return None;
        }
    }
    Some(body)
}

/// Gets the templates when the list changed. Returns whether anything is new.
pub async fn refresh(c: &Gateway) -> Result<bool, Refusal> {
    let site = &c.community;
    if !site.is_open() {
        return Ok(false);
    }
    let _one_at_a_time = site.looking.lock().await;
    let known = c.library.community();
    let answer = site
        .web
        .get(site.url("templates"))
        .header(header::IF_NONE_MATCH, &known.tag)
        .timeout(WAIT)
        .send()
        .await
        .map_err(|_| no_connection())?;
    if answer.status() == StatusCode::NOT_MODIFIED {
        return Ok(false);
    }
    if !answer.status().is_success() {
        return Err(no_connection());
    }
    let tag = answer.headers().get(header::ETAG).and_then(|t| t.to_str().ok()).unwrap_or_default().to_owned();
    let body = read(answer, MOST_LIST_BYTES).await.ok_or_else(no_connection)?;
    let list: List = serde_json::from_slice(&body).map_err(|_| no_connection())?;
    let mut usable: Vec<CommunityTemplate> = list.templates.into_iter().filter(CommunityTemplate::is_usable).collect();

    let changed: Vec<(String, Vec<String>)> = usable
        .iter()
        .filter(|t| known.versions.get(&t.slug) != Some(&t.version))
        .map(|t| (t.slug.clone(), t.pictures.clone()))
        .collect();
    let got: Vec<(String, Option<Vec<Vec<u8>>>)> = stream::iter(
        changed.into_iter().map(|(slug, addresses)| async move { (slug, pictures(site, &addresses).await) }),
    )
    .buffer_unordered(4)
    .collect()
    .await;
    let mut fetched = HashMap::new();
    let mut complete = true;
    for (slug, files) in got {
        match files {
            Some(files) => {
                fetched.insert(slug, files);
            }
            // shown next time, when its pictures arrive
            None => {
                usable.retain(|t| t.slug != slug);
                complete = false;
            }
        }
    }
    // without the tag the next look asks for the whole list again
    let tag = if complete { tag } else { String::new() };
    with_library(c, move |l| {
        l.replace_community(&tag, usable, &fetched)?;
        Ok(json!({}))
    })
    .await?;
    Ok(true)
}

async fn pictures(site: &Site, addresses: &[String]) -> Option<Vec<Vec<u8>>> {
    let mut files = Vec::new();
    for address in addresses {
        let path = address.strip_prefix("/v1/pictures/")?;
        if !path.chars().all(|c| c.is_ascii_alphanumeric() || "-/.".contains(c)) || path.contains("..") {
            return None;
        }
        let answer = site.web.get(site.url(&format!("pictures/{path}"))).timeout(WAIT).send().await.ok()?;
        if !answer.status().is_success() {
            return None;
        }
        files.push(read(answer, MOST_PICTURE_BYTES).await.filter(|f| f.starts_with(&[0xff, 0xd8, 0xff]))?);
    }
    Some(files)
}

/// What the interface shows about the connection.
pub async fn view(c: &Gateway) -> Reply {
    let site = &c.community;
    if !site.is_open() {
        return Ok(json!({"open": false}));
    }
    let mut state = json!({"open": true, "site": site.address, "joined": false});
    match site.joining().clone() {
        Joining::Waiting { code, url } => state["waiting"] = json!({"code": code, "url": url}),
        Joining::Failed(why) => state["error"] = why.into(),
        Joining::No => {}
    }
    if site.token().is_some() {
        let me = site.ask(site.signed(site.web.get(site.url("me")))?).await?;
        if me["person"].is_object() {
            let mine = site.ask(site.signed(site.web.get(site.url("mine")))?).await?;
            state["joined"] = true.into();
            state["name"] = me["person"]["name"].clone();
            let mut shared = serde_json::Map::new();
            for own in c.library.templates()?.iter().filter(|t| t.own) {
                // newest first, so the first match says what happened last
                let sent =
                    mine["templates"].as_array().into_iter().flatten().find(|t| t["slug"] == site_slug(&own.name));
                if let Some(sent) = sent {
                    shared.insert(own.slug.clone(), json!({"status": sent["status"], "note": sent["note"]}));
                }
            }
            state["shared"] = shared.into();
        } else {
            let _ = std::fs::remove_file(&site.account);
        }
    }
    Ok(state)
}

/// The short name the site makes from a template's name.
fn site_slug(name: &str) -> String {
    slug(name).chars().take(36).collect::<String>().trim_matches('-').to_owned()
}

/// Commands from the interface: `refresh`, `join`, `leave`, `name` and `share`.
pub async fn act(c: &Arc<Gateway>, input: Value) -> Reply {
    let site = &c.community;
    if !site.is_open() {
        return Err(refuse("The community is not open yet"));
    }
    match input["do"].as_str().unwrap_or_default() {
        "refresh" => {
            refresh(c).await?;
            with_library(c, |l| Ok(json!({"templates": l.templates()?}))).await
        }
        "join" => join(c).await,
        "leave" => {
            *site.joining() = Joining::No;
            if site.token().is_some() {
                // forgotten here even when the site cannot be reached
                let _ = site.ask(site.signed(site.web.post(site.url("sign-out")))?).await;
                let _ = std::fs::remove_file(&site.account);
            }
            view(c).await
        }
        "name" => {
            let body = json!({"name": input["name"]}).to_string();
            site.ask(site.signed(site.web.post(site.url("me")))?.body(body)).await?;
            view(c).await
        }
        "share" => share(c, input["slug"].as_str().unwrap_or_default().to_owned(), input["agree"] == true).await,
        _ => Err(bad_request()),
    }
}

/// Opens the browser and waits there for the user to allow this app.
async fn join(c: &Arc<Gateway>) -> Reply {
    let site = &c.community;
    let link = site.ask(site.web.post(site.url("app-links"))).await?;
    let text = |key: &str| link[key].as_str().unwrap_or_default().to_owned();
    let (secret, code, url) = (text("secret"), text("code"), text("url"));
    // only a page of the site itself is ever opened
    if secret.is_empty() || !url.starts_with(&format!("{}/link?id=", site.address)) {
        return Err(no_connection());
    }
    *site.joining() = Joining::Waiting { code: code.clone(), url: url.clone() };
    system::open_link(&url);
    let gateway = c.clone();
    tokio::spawn(async move {
        let site = &gateway.community;
        let still_wanted = || matches!(&*site.joining(), Joining::Waiting { code: now, .. } if *now == code);
        let until = tokio::time::Instant::now() + Duration::from_secs(600);
        while tokio::time::Instant::now() < until && still_wanted() {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let request = site.web.post(site.url("app-links/collect")).body(json!({"secret": secret}).to_string());
            let end = match site.ask(request).await {
                Ok(answer) => match answer["token"].as_str() {
                    Some(token) if save_private(&site.account, &json!({"token": token})).is_ok() => Joining::No,
                    Some(_) => Joining::Failed("The connection could not be saved on this computer".into()),
                    None => continue,
                },
                Err(Refusal(StatusCode::BAD_GATEWAY, _)) => continue, // the connection may come back
                Err(Refusal(_, why)) => Joining::Failed(why),
            };
            if still_wanted() {
                *site.joining() = end;
            }
            return;
        }
        if still_wanted() {
            *site.joining() = Joining::Failed("Nobody allowed the connection in time. Try again".into());
        }
    });
    view(c).await
}

/// Sends one of the user's own templates to be reviewed. Only its text and demo pictures leave this computer:
/// never the page, the reference frames or the name of the video it came from.
async fn share(c: &Gateway, asked: String, agree: bool) -> Reply {
    let site = &c.community;
    let template =
        c.library.template(&asked)?.filter(|t| t.own).ok_or_else(|| refuse("Only your own skills can be shared"))?;
    if template.pictures.is_empty() {
        return Err(refuse("Draw the demo pictures first, so people can see what this skill makes"));
    }
    let needs = template.details.as_ref().map(|d| d.needs.clone()).unwrap_or_default();
    let text = json!({
        "name": template.name, "description": template.description, "story": template.story, "look": template.look,
        "captions": template.captions, "rules": template.rules, "kind": template.kind, "pack": takeworks_library::pack_on_site(&template.pack),
        "clock": template.clock, "type": template.story_type, "palette": template.palette, "needs": needs, "agree": agree,
    });
    let mut parts = vec![("template", None, text.to_string().into_bytes())];
    for (number, picture) in c.library.demo_pictures(&template.slug).iter().take(6).enumerate() {
        let file = tokio::fs::read(picture).await.map_err(takeworks_library::Error::Io)?;
        parts.push(("picture", Some(format!("{}.jpg", number + 1)), file));
    }
    let edge = format!("takeworks-{}", uuid::Uuid::new_v4());
    let request = site
        .signed(site.web.post(site.url("templates")))?
        .header(header::CONTENT_TYPE, format!("multipart/form-data; boundary={edge}"))
        .body(form(&edge, parts));
    let sent = site.ask(request).await?;
    let mut state = view(c).await?;
    state["sent"] = sent["slug"].clone();
    Ok(state)
}

fn form(edge: &str, parts: Vec<(&str, Option<String>, Vec<u8>)>) -> Vec<u8> {
    let mut body = Vec::new();
    for (field, file, content) in parts {
        let file = file.map_or_else(String::new, |name| format!("; filename=\"{name}\"\r\nContent-Type: image/jpeg"));
        body.extend(format!("--{edge}\r\nContent-Disposition: form-data; name=\"{field}\"{file}\r\n\r\n").bytes());
        body.extend(content);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{edge}--\r\n").bytes());
    body
}

/// Writes a file only this user can read.
pub fn save_private(path: &Path, value: &Value) -> std::io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    // temporary files are private from the start
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut file, value.to_string().as_bytes())?;
    file.persist(path)?;
    Ok(())
}

/// Looks for new templates, now and every hour.
pub async fn keep_up(c: Arc<Gateway>) {
    if !c.community.is_open() {
        return;
    }
    tokio::time::sleep(Duration::from_secs(5)).await;
    loop {
        if matches!(refresh(&c).await, Ok(true)) {
            c.desk.productions.events.send(json!({"templates": 1}));
        }
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_keeps_file_bytes_as_they_are() {
        let body = form(
            "e",
            vec![("template", None, b"{}".to_vec()), ("picture", Some("anh-1.jpg".into()), vec![255, 0, 13])],
        );
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with("--e\r\nContent-Disposition: form-data; name=\"template\"\r\n\r\n{}\r\n--e\r\n"));
        assert!(body.windows(4).any(|w| w == [255, 0, 13, 13]));
        assert!(text.ends_with("\r\n--e--\r\n"));
    }
}
