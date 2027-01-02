//! The routes of the videos: looking at them, making them, and every command of the studio.

use std::{collections::BTreeMap, convert::Infallible, fmt::Write, path::PathBuf, sync::Arc, time::Duration};

use axum::{
    body::Body,
    extract::Request,
    http::{Method, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
};
use futures_util::{Stream, stream};
use serde_json::{Value, json};
use takeworks_pipeline::{ByHand, FillIn, Live, Maker, NewVideo, Production, RECORDINGS, idea_of_recording};
use tokio::sync::broadcast::{Receiver, error::RecvError};

use crate::{
    commands::{Refusal, Reply, answer, bad_request, read_input, refuse, with_library},
    gateway::{Gateway, isolate, json_response},
    system,
    upload::Upload,
};

const MAX_IDEA: usize = 4000;
const MAX_PICTURE_BYTES: u64 = 30_000_000;
const MAX_RECORDING_BYTES: u64 = 2_000_000_000;
const MAX_SONG_BYTES: u64 = 60 << 20;
/// How often what an agent writes is sent on.
const LIVE_PAUSE: Duration = Duration::from_millis(50);
/// Changes this close together are told as one.
const EVENT_PAUSE: Duration = Duration::from_millis(80);
const HEARTBEAT: Duration = Duration::from_secs(10);

fn missing() -> Refusal {
    Refusal(StatusCode::NOT_FOUND, "Video not found".into())
}

fn find(c: &Gateway, id: &str) -> Result<Maker, Refusal> {
    let production = c.desk.productions.get(id).ok_or_else(missing)?;
    match production.held() {
        Some(why) => Err(Refusal(StatusCode::CONFLICT, why)),
        None => Ok(c.desk.maker(production)),
    }
}

// ---- looking

/// Answers what windows read about videos. `None`: another part answers.
pub async fn show(c: &Gateway, path: &[&str], query: &str, range: Option<&str>) -> Option<Response> {
    Some(match path {
        ["p", id, "timeline.wav"] => timeline_sound(&find(c, id).ok()?, false, range).await,
        ["p", id, "timeline-before.wav"] => timeline_sound(&find(c, id).ok()?, true, range).await,
        ["p", id, "text.png"] => text_picture(find(c, id).ok()?, query).await,
        ["api", "text-choices"] => json_response(&c.desk.text_choices()),
        ["api", "sounds"] => answer(shipped_sounds(c)),
        ["api", "videos"] => {
            let all = c.desk.productions.list().into_iter();
            json_response(&all.map(|production| c.desk.maker(production).summary()).collect())
        }
        ["api", "events"] => live_response(events(c.desk.productions.events.listen(), c.desk.productions.clone())),
        ["api", id] => {
            let maker = c.desk.maker(c.desk.productions.get(id)?);
            // it counts the older pages on the disk
            json_response(&tokio::task::spawn_blocking(move || maker.view()).await.unwrap_or_default())
        }
        ["api", id, "live"] => live_response(live(c.desk.productions.get(id)?)),
        ["api", id, "draft"] => {
            let drawing = find(c, id).ok()?.drawing();
            let page = if drawing.is_unfinished { drawing.page } else { String::new() };
            json_response(&json!({"v": drawing.version, "measure": drawing.is_unfinished, "text": page}))
        }
        ["api", id, "values"] => {
            let maker = find(c, id).ok()?;
            let values = tokio::task::spawn_blocking(move || maker.fill_in_values()).await.ok()?.ok()?;
            json_response(&values.unwrap_or_else(|| json!({})))
        }
        ["p", id, "web", "board.html"] => draft_page(c, &find(c, id).ok()?, query),
        _ => return None,
    })
}

/// The most of the sound that is sent at once. A player asks for more when it needs it.
const MOST_SOUND: u64 = 4 << 20;

/// The picture of a text, which the question describes as JSON. The same text always looks the same, so it is kept.
async fn text_picture(maker: Maker, query: &str) -> Response {
    let mut parts = query.split('&');
    let asked = percent_encoding::percent_decode_str(parts.next().unwrap_or_default()).decode_utf8();
    // `caption`: it is one. `caption=2-ffcc00`: with the third word in this colour
    let caption = parts.find_map(|part| part.strip_prefix("caption"));
    let light = caption.and_then(|light| light.strip_prefix('=')).and_then(|light| {
        let (word, color) = light.split_once('-')?;
        Some((word.parse().ok()?, serde_json::from_value(json!(format!("#{color}"))).ok()?))
    });
    let text = asked.ok().and_then(|text| serde_json::from_str(&text).ok());
    let Some(text) = text else { return answer(Err(bad_request())) };
    let is_caption = caption.is_some();
    let drawn = tokio::task::spawn_blocking(move || {
        let drawn = if is_caption { maker.draw_caption(&text, light)? } else { maker.draw_text(&text)? };
        Ok::<_, takeworks_pipeline::Error>((drawn.png()?, drawn.missing))
    });
    match drawn.await {
        Ok(Ok((png, missing))) => {
            let missing = percent_encoding::utf8_percent_encode(&missing, percent_encoding::NON_ALPHANUMERIC);
            let head = [
                ("content-type", "image/png".to_owned()),
                ("cache-control", "max-age=86400".to_owned()),
                ("x-missing", missing.to_string()),
            ];
            (head, png).into_response()
        }
        _ => answer(Err(refuse("Could not draw the text"))),
    }
}

/// What is heard of the timeline, mixed while it is sent.
async fn timeline_sound(maker: &Maker, is_before: bool, range: Option<&str>) -> Response {
    let mixes = maker.clone();
    // the sound of a clip at another speed may have to be made first
    let sound =
        tokio::task::spawn_blocking(move || if is_before { mixes.arrangement_before() } else { mixes.arrangement() });
    let Some(sound) = sound.await.ok().flatten() else { return answer(Err(missing())) };
    let all = sound.bytes();
    let (from, to) = match range.map(|range| asked_bytes(range, all)) {
        Some(None) => {
            let refused = [(header::CONTENT_RANGE, format!("bytes */{all}"))];
            return (StatusCode::RANGE_NOT_SATISFIABLE, refused).into_response();
        }
        Some(Some((from, to))) => (from, to.min(from + MOST_SOUND)),
        None => (0, all),
    };
    let head = [
        (header::CONTENT_TYPE, "audio/wav".to_owned()),
        (header::ACCEPT_RANGES, "bytes".to_owned()),
        (header::CACHE_CONTROL, "no-store".to_owned()),
        (header::CONTENT_LENGTH, (to - from).to_string()),
    ];
    let pieces = stream::unfold((Arc::new(sound), from), move |(sound, at)| async move {
        if at >= to {
            return None;
        }
        let next = (at + (1 << 20)).min(to);
        let mixer = sound.clone();
        let bytes = tokio::task::spawn_blocking(move || mixer.read(at, next)).await.map_err(std::io::Error::other);
        let bytes = bytes.and_then(|bytes| bytes.map_err(std::io::Error::other));
        let next = if bytes.is_ok() { next } else { to };
        Some((bytes, (sound, next)))
    });
    let mut response = (head, Body::from_stream(pieces)).into_response();
    if range.is_some() {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        if let Ok(part) = format!("bytes {from}-{}/{all}", to - 1).parse() {
            response.headers_mut().insert(header::CONTENT_RANGE, part);
        }
    }
    response
}

/// `bytes=0-99`, `bytes=100-` or `bytes=-5` as the first byte and the one after the last. `None`: it makes no sense.
fn asked_bytes(range: &str, all: u64) -> Option<(u64, u64)> {
    let (from, to) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (from, to) = match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(from), Ok(to)) => (from, to.saturating_add(1).min(all)),
        (Ok(from), Err(_)) if to.is_empty() => (from, all),
        (Err(_), Ok(last)) if from.is_empty() => (all.saturating_sub(last), all),
        _ => return None,
    };
    (from < to).then_some((from, to))
}

/// The sound effects that ship with the app.
fn shipped_sounds(c: &Gateway) -> Reply {
    Ok(c.desk.shipped_sounds()?)
}

fn live_response(events: impl Stream<Item = Result<Event, Infallible>> + Send + 'static) -> Response {
    let mut response = Sse::new(events).keep_alive(KeepAlive::new().interval(HEARTBEAT)).into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, header::HeaderValue::from_static("no-store"));
    response
}

/// Every note, and only the last one of a video that changed many times in a row.
fn events(
    notes: Receiver<Value>,
    all: Arc<takeworks_pipeline::Productions>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((notes, all, Vec::new()), async |(mut notes, all, mut ready)| {
        while ready.is_empty() {
            let mut heard = Vec::new();
            match notes.recv().await {
                Ok(note) => heard.push(note),
                // this window slept: it looks at everything again
                Err(RecvError::Lagged(_)) => heard.extend(everything(&all)),
                Err(RecvError::Closed) => return None,
            }
            tokio::time::sleep(EVENT_PAUSE).await;
            while let Ok(note) = notes.try_recv() {
                heard.push(note);
            }
            ready = latest(heard);
            ready.reverse();
        }
        let event = Event::default().data(ready.pop()?.to_string());
        Some((Ok(event), (notes, all, ready)))
    })
}

fn everything(all: &takeworks_pipeline::Productions) -> Vec<Value> {
    let videos = all.list().into_iter().map(|video| json!({"id": video.id(), "v": video.read(|v| v.revision)}));
    videos.chain([json!({"projects": 1}), json!({"footage": 1})]).collect()
}

fn latest(notes: Vec<Value>) -> Vec<Value> {
    let (videos, others): (Vec<_>, Vec<_>) = notes.into_iter().partition(|note| note.get("v").is_some());
    let mut last = BTreeMap::new();
    for note in videos {
        last.insert(note["id"].as_str().unwrap_or_default().to_owned(), note);
    }
    last.into_values().chain(others).collect()
}

/// What an agent writes. Each text comes whole once, after that only what was added.
fn live(video: Arc<Production>) -> impl Stream<Item = Result<Event, Infallible>> {
    stream::unfold((video, Live::default()), async |(video, sent)| {
        loop {
            let now = video.live();
            if let Some(note) = news(&sent, &now) {
                return Some((Ok(Event::default().data(note.to_string())), (video, now)));
            }
            tokio::time::sleep(LIVE_PAUSE).await;
        }
    })
}

fn news(sent: &Live, now: &Live) -> Option<Value> {
    if sent == now {
        return None;
    }
    if now.n == 0 {
        return Some(json!({"n": 0}));
    }
    match now.text.strip_prefix(&sent.text) {
        Some(added) if sent.n == now.n => Some(json!({"n": now.n, "add": added, "ended": now.ended})),
        _ => Some(json!(now)),
    }
}

/// The page while it is being drawn, with the script that steers it. `cut`: only so many UTF-16 units of it.
fn draft_page(c: &Gateway, maker: &Maker, query: &str) -> Response {
    let value = |name: &str| query.split('&').find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='));
    let mut page = maker.drawing().page;
    if let Some(length) = value("cut").and_then(|length| length.parse().ok()) {
        page.truncate(units(&page, length));
    }
    if page.rfind("<script") > page.rfind("</script") {
        page += "\n</script>";
    }
    let script = if value("look") == Some("1") { "editor.js" } else { "board.js" };
    let Ok(script) = std::fs::read_to_string(c.folders.assets.join("preview").join(script)) else {
        return answer(Err(Refusal(StatusCode::NOT_FOUND, "Not found".into())));
    };
    let _ = write!(page, "<script>{script}</script>");
    isolate(([(header::CONTENT_TYPE, "text/html; charset=utf-8")], page).into_response(), &c.origin)
}

/// Where in the text so many UTF-16 units end, the way a browser counts.
fn units(text: &str, length: usize) -> usize {
    let mut left = length;
    for (at, letter) in text.char_indices() {
        if letter.len_utf16() > left {
            return at;
        }
        left -= letter.len_utf16();
    }
    text.len()
}

/// The sound of a song.
pub async fn song_file(c: &Gateway, name: &str) -> Option<PathBuf> {
    let code = name.strip_suffix(".m4a")?.to_owned();
    with_library(c, move |library| Ok(library.track(&code)?.map(|track| library.track_file(&track.code)))).await.ok()?
}

// ---- making

/// Does what a window asks for. The request comes back when it belongs to another part.
#[allow(clippy::result_large_err, reason = "the error is the untouched request, used right away")]
pub async fn change(c: &Gateway, request: Request) -> Result<Response, Request> {
    let path = request.uri().path().trim_matches('/').to_owned();
    let path: Vec<&str> = path.split('/').collect();
    let is_known = matches!(
        path[..],
        [
            "api",
            "create"
                | "create-by-hand"
                | "fill-in"
                | "record"
                | "music"
                | "open"
                | "footage-path"
                | "use-recording"
                | "brand"
        ] | ["api", _, _]
    );
    if *request.method() != Method::POST || !is_known {
        return Err(request);
    }
    if request.headers().get("x-sk").is_none_or(|x| x != "1") {
        return Ok(answer(Err(Refusal(StatusCode::FORBIDDEN, "Not allowed".into()))));
    }
    Ok(answer(match path[..] {
        ["api", "create"] => create(c, request).await,
        ["api", "create-by-hand"] => create_by_hand(c, request).await,
        ["api", "fill-in"] => create_fill_in(c, request).await,
        ["api", "open"] => open(c, request).await,
        ["api", "footage-path"] => add_footage_path(c, request).await,
        ["api", "use-recording"] => use_recording(c, request).await,
        ["api", "brand"] => change_brand(c, request).await,
        ["api", "record"] => receive(request, async |file| record(c, file).await).await,
        ["api", "music"] => receive(request, async |file| add_song(c, file).await).await,
        ["api", id, "picture"] => receive(request, async |file| add_picture(c, id, file).await).await,
        ["api", id, "swap-voice"] => receive(request, async |file| swap_voice(c, id, file).await).await,
        ["api", id, "remove"] => remove(c, id).await,
        ["api", id, name] => command(c, id, name, request).await,
        _ => Err(missing()),
    }))
}

async fn receive(request: Request<Body>, work: impl AsyncFnOnce(&mut Upload) -> Reply) -> Reply {
    let mut file = Upload::of(request)?;
    let result = work(&mut file).await;
    if result.is_err() {
        file.drain().await;
    }
    result
}

/// On one line, without spaces around it.
fn one_line(text: &str, most: usize) -> String {
    takeworks_library::one_line(text, most)
}

async fn create(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let text = |name: &str| input[name].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let idea = one_line(input["idea"].as_str().unwrap_or_default(), MAX_IDEA);
    let lines = |value: &Value| -> Option<Vec<String>> {
        let lines: Vec<String> = value
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .map(|line| one_line(line, 400))
            .filter(|line| !line.is_empty())
            .take(80)
            .collect();
        (!lines.is_empty()).then_some(lines)
    };
    // "use my words exactly": the words they typed are the script
    let script =
        lines(&input["script"]).or_else(|| (input["exact"] == true && !idea.is_empty()).then(|| vec![idea.clone()]));
    let music =
        text("music_code").or_else(|| input["music"]["code"].as_str().filter(|s| !s.is_empty()).map(str::to_owned));
    let new = NewVideo {
        idea,
        is_automatic: input["mode"] == "auto",
        project: text("project"),
        skip_style: input["skip_style"] == true,
        aspect: text("aspect"),
        usual_aspect: text("default_aspect"),
        documents: input["documents"].clone(),
        outside: text("outside").map(|name| name.chars().take(40).collect()),
        choices: input["choices"].as_object().cloned(),
        is_paused: input["running"] == false,
        recording: None,
        music,
        script,
        seconds: input["seconds"].as_f64().filter(|seconds| (5.0..=600.0).contains(seconds)),
    };
    Ok(c.desk.create(new).await?.view())
}

/// `{"title", "aspect", "project"}`, all optional. No agent is needed.
async fn create_by_hand(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let text = |name: &str| input[name].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let new = ByHand { title: text("title"), aspect: text("aspect"), project: text("project") };
    Ok(c.desk.create_by_hand(new).await?.view())
}

/// `{"skill", "values", "project", "title"}`: creates and builds a video from a built-in fill-in skill without an agent.
async fn create_fill_in(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let text = |name: &str| input[name].as_str().filter(|text| !text.is_empty()).map(str::to_owned);
    let skill = text("skill").ok_or_else(|| refuse("Choose a skill first"))?;
    let values = input["values"].as_object().cloned().unwrap_or_default();
    let new = FillIn { skill, values, project: text("project"), title: text("title") };
    Ok(c.desk.create_fill_in(new).await?.view())
}

/// Shows a video in the windows that are open, for another program.
async fn open(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let id = find(c, input["id"].as_str().unwrap_or_default())?.production().id().to_owned();
    let view = input["view"].as_str().filter(|view| matches!(*view, "chat" | "studio"));
    c.desk.productions.events.send(json!({"open": id, "view": view}));
    Ok(json!({}))
}

/// Stores a recording. The folder goes away unless the file is moved out of it.
async fn save_recording(c: &Gateway, file: &mut Upload) -> Result<(tempfile::TempDir, PathBuf), Refusal> {
    let kind = file.extension();
    if !RECORDINGS.contains(&kind.as_str()) {
        let kinds = RECORDINGS.map(|kind| format!(".{kind}")).join(", ");
        return Err(Refusal(StatusCode::BAD_REQUEST, format!("Audio or video files only: {kinds}")));
    }
    let folder = c.library.new_work_folder()?;
    let path = folder.path().join(format!("recording.{kind}"));
    file.save(&path, MAX_RECORDING_BYTES, "The file is empty or larger than 2 GB").await?;
    Ok((folder, path))
}

async fn record(c: &Gateway, file: &mut Upload) -> Reply {
    let (_folder, recording) = save_recording(c, file).await?;
    let new = NewVideo {
        idea: idea_of_recording(file.file_name(), c.desk.crew.language()),
        is_automatic: file.about.mode == "auto",
        project: file.about.project.clone().filter(|project| !project.is_empty()),
        aspect: file.about.aspect.clone(),
        recording: Some(recording),
        ..NewVideo::default()
    };
    Ok(c.desk.create(new).await?.view())
}

async fn swap_voice(c: &Gateway, id: &str, file: &mut Upload) -> Reply {
    let maker = find(c, id)?;
    maker.check_voice_swap()?;
    let (_folder, recording) = save_recording(c, file).await?;
    let name = file.file_name().to_owned();
    let changed = maker.clone();
    tokio::task::spawn_blocking(move || changed.swap_voice(&recording, &name))
        .await
        .map_err(|_| refuse("The upload stopped halfway"))??;
    Ok(maker.view())
}

async fn add_picture(c: &Gateway, id: &str, file: &mut Upload) -> Reply {
    let maker = find(c, id)?;
    let folder = c.library.new_work_folder()?;
    let path = folder.path().join("picture");
    file.save(&path, MAX_PICTURE_BYTES, "The image is empty or larger than 30 MB").await?;
    let bytes = tokio::fs::read(&path).await.map_err(crate::upload::broken)?;
    Ok(json!(maker.add_picture(bytes, &file.about.name).await?))
}

async fn add_song(c: &Gateway, file: &mut Upload) -> Reply {
    let folder = c.library.new_work_folder()?;
    let path = folder.path().join("song");
    file.save(&path, MAX_SONG_BYTES, "Music can be at most 60 MB").await?;
    Ok(json!(c.desk.add_song(path, file.about.name.clone()).await?))
}

/// Files that belonged only to this video move up a level.
async fn remove(c: &Gateway, id: &str) -> Reply {
    let maker = find(c, id)?;
    tokio::task::spawn_blocking(move || maker.remove()).await.map_err(|_| missing())??;
    let scope = format!("video:{id}");
    match with_library(c, move |library| Ok(library.release_footage(&scope)?)).await {
        Ok(()) => c.desk.productions.events.send(json!({"footage": 1})),
        Err(e) => takeworks_video::diagnostic!("could not keep the footage of a removed video: {}", e.1),
    }
    Ok(json!({}))
}

async fn command(c: &Gateway, id: &str, name: &str, request: Request) -> Reply {
    let maker = find(c, id)?;
    let input = read_input(request).await?;
    match name {
        "aspect" => return Ok(maker.change_frame(input["aspect"].as_str().unwrap_or_default()).await?.view()),
        "studio_timeline" => {
            return maker.studio_timeline().await?.ok_or_else(|| refuse(maker.no_timeline_reason()));
        }
        "studio_edit" => {
            let result = maker.studio_edit(&input).await?;
            if result.starts_with("Nothing was changed") {
                return Err(refuse(result));
            }
            return Ok(json!(result));
        }
        "studio_frame" => {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            let at = input["frame"].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(bad_request)?;
            return Ok(json!(STANDARD.encode(maker.studio_frame(at).await?)));
        }
        "studio_verify" => {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            let mut report = maker.studio_verify(&input).await?;
            if input["include_strip"] == true
                && let Some(bytes) = maker.studio_verify_strip().await?
            {
                report["strip_jpeg_base64"] = json!(STANDARD.encode(bytes));
            }
            return Ok(report);
        }
        "light" => return Ok(maker.light_copies()),
        "open_video" => system::open_file(&maker.file_to_open()?),
        "reveal_video" => system::reveal(&maker.file_to_open()?),
        "open_package" => system::open_file(&maker.package_folder()?),
        _ => maker.command(name, &input).await?,
    }
    Ok(maker.view())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_player_gets_the_bytes_it_asks_for() {
        assert_eq!(asked_bytes("bytes=0-1", 100), Some((0, 2)));
        assert_eq!(asked_bytes("bytes=40-", 100), Some((40, 100)));
        assert_eq!(asked_bytes("bytes=40-999", 100), Some((40, 100)));
        assert_eq!(asked_bytes("bytes=-5", 100), Some((95, 100)));
        for wrong in ["bytes=100-", "bytes=9-3", "bytes=-", "bytes=a-b", "lines=0-1", "bytes=-0"] {
            assert_eq!(asked_bytes(wrong, 100), None, "{wrong}");
        }
    }

    #[test]
    fn only_the_last_change_of_a_video_is_told() {
        let notes = vec![
            json!({"id": "a", "v": 1}),
            json!({"projects": 1}),
            json!({"id": "b", "v": 5}),
            json!({"id": "a", "v": 2}),
        ];
        assert_eq!(latest(notes), [json!({"id": "a", "v": 2}), json!({"id": "b", "v": 5}), json!({"projects": 1})]);
    }

    #[test]
    fn a_text_comes_whole_and_then_in_pieces() {
        let text = |n, text: &str, ended| Live { n, kind: "script", text: text.into(), ended };
        let none = Live::default();
        assert_eq!(news(&none, &none), None);
        assert_eq!(news(&none, &text(1, "Một", false)).unwrap()["text"], "Một");
        let added = news(&text(1, "Một", false), &text(1, "Một hai", true)).unwrap();
        assert_eq!(added, json!({"n": 1, "add": " hai", "ended": true}));
        assert_eq!(news(&text(1, "Một", false), &text(1, "Hai", false)).unwrap()["text"], "Hai");
        assert_eq!(news(&text(1, "Một", false), &text(2, "Một hai", false)).unwrap()["text"], "Một hai");
        assert_eq!(news(&text(2, "x", true), &none), Some(json!({"n": 0})));
    }

    #[test]
    fn a_page_is_cut_where_the_browser_counts() {
        assert_eq!((units("a😀b", 1), units("a😀b", 2), units("a😀b", 3), units("a😀b", 9)), (1, 1, 5, 6));
    }
}

/// A file on this computer, read into the library or a project's brand. Only an absolute path to a normal file: no
/// links and no folders. A folder TakeWorks has not read before needs the person's yes in the app.
async fn add_footage_path(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let (path, name, meta) = checked_path(&input)?;
    let role = input["role"].as_str().unwrap_or_default().trim().to_lowercase();
    let video = input["video"].as_str().filter(|id| !id.is_empty()).map(str::to_owned);
    let project = match input["project"].as_str().filter(|id| !id.is_empty()) {
        Some(project) => Some(project.to_owned()),
        None => video
            .as_deref()
            .and_then(|id| c.desk.productions.get(id))
            .and_then(|production| production.read(|video| video.project.clone())),
    };
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_lowercase();
    // logos, fonts and reference pictures belong to a project's brand
    let brand_role = match role.as_str() {
        "logo" | "logo-light" => Some(takeworks_library::BrandRole::LogoLight),
        "logo-dark" => Some(takeworks_library::BrandRole::LogoDark),
        "font" | "font-text" | "headline" | "font-headline" | "text" => Some(takeworks_library::BrandRole::Headline),
        "code" | "font-code" => Some(takeworks_library::BrandRole::Code),
        "reference" => Some(takeworks_library::BrandRole::Reference),
        "" if matches!(ext.as_str(), "ttf" | "otf" | "woff2") => Some(takeworks_library::BrandRole::Text),
        _ => None,
    };
    if let Some(brand_role) = brand_role {
        let Some(project) = project else {
            return Err(refuse(
                "Logos, fonts and reference pictures belong to a project's brand. Give the project, or a video in it",
            ));
        };
        if !brand_role.accepts(&ext) {
            return Err(refuse(brand_role.unsupported()));
        }
        let size = meta.len();
        if size == 0 || size > brand_role.most_bytes() {
            return Err(refuse(format!("The file must be between 1 byte and {} MB", brand_role.most_bytes() >> 20)));
        }
        let source = path.clone();
        let saved = with_library(c, move |l| Ok(as_json(l.add_brand_file(&project, &source, brand_role)?)?)).await?;
        c.tell(json!({"brand": 1}));
        return Ok(saved);
    }
    // footage: the role, when given, has to fit the kind of file
    use takeworks_library::FootageKind;
    let kind = FootageKind::of(&name)
        .ok_or_else(|| refuse("This kind of file is not supported. Use a clip, a picture, a song, a logo or a font"))?;
    let wanted = match role.as_str() {
        "" => None,
        "clip" | "video" => Some(FootageKind::Video),
        "picture" | "image" | "photo" => Some(FootageKind::Image),
        "song" | "music" | "voice" | "audio" => Some(FootageKind::Audio),
        other => {
            return Err(refuse(format!(
                "Unknown role \"{other}\". Use clip, picture, song, logo-light, logo-dark, font-headline, font-text, font-code or reference"
            )));
        }
    };
    if let Some(wanted) = wanted
        && wanted != kind
    {
        let what = match kind {
            FootageKind::Video => "a video clip",
            FootageKind::Image => "a picture",
            FootageKind::Audio => "a sound",
        };
        return Err(refuse(format!("That role does not fit the file: it is {what}")));
    }
    let size = meta.len();
    if size == 0 || size > takeworks_library::MAX_FOOTAGE_BYTES {
        return Err(refuse("The file must be between 1 byte and 8 GB"));
    }
    let scope = match (&video, &project) {
        (Some(id), _) => format!("video:{id}"),
        (None, Some(id)) => format!("project:{id}"),
        (None, None) => "all".to_owned(),
    };
    let may_read = {
        let path = path.clone();
        with_library(c, move |l| Ok(l.may_read(&path)?)).await?
    };
    if !may_read {
        let folder = path.parent().unwrap_or(&path).to_path_buf();
        let Some(id) = video.as_deref() else {
            return Err(refuse(format!(
                "TakeWorks has not read from {} before. The person has to allow that folder in the app: give a video of this project so TakeWorks can ask them",
                folder.display()
            )));
        };
        let maker = find(c, id)?;
        let allowed = maker.ask_folder_permission(&folder).await?;
        if !allowed {
            return Err(refuse(format!("The person did not allow reading from {}", folder.display())));
        }
    }
    let source = path.clone();
    let added = with_library(c, move |l| Ok(as_json(l.add_footage(&source, &name, &scope, "")?)?)).await?;
    c.tell(json!({"footage": 1}));
    Ok(added)
}

fn as_json(value: impl serde::Serialize) -> Result<Value, Refusal> {
    serde_json::to_value(value).map_err(|e| Refusal(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))
}

/// Only an absolute path to a normal file: no links, no folders. Returns the path, its name and what the disk says.
fn checked_path(input: &Value) -> Result<(PathBuf, String, std::fs::Metadata), Refusal> {
    let path = input["path"]
        .as_str()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .ok_or_else(|| refuse("Give the full path of a file"))?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(refuse("Give the full path of the file, starting from the root"));
    }
    let meta = std::fs::symlink_metadata(&path).map_err(|_| refuse("There is no file at that path"))?;
    if meta.file_type().is_symlink() {
        return Err(refuse("Links are not accepted. Give the path of the file itself"));
    }
    if meta.is_dir() {
        return Err(refuse("This is a folder. Give the path of one file"));
    }
    if !meta.is_file() {
        return Err(refuse("Only normal files are accepted"));
    }
    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default().trim().to_owned();
    if name.is_empty() {
        return Err(refuse("The file has no name"));
    }
    Ok((path, name, meta))
}

/// A finished voice file as the narration of a video: TakeWorks listens to it, matches it with the script lines and
/// times the scenes to it.
async fn use_recording(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let id = input["video"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| refuse("Give the id of a video"))?;
    let (path, name, meta) = checked_path(&input)?;
    let ext = path.extension().and_then(|ext| ext.to_str()).unwrap_or_default().to_lowercase();
    if !RECORDINGS.contains(&ext.as_str()) {
        let kinds = RECORDINGS.map(|kind| format!(".{kind}")).join(", ");
        return Err(refuse(format!("Audio or video files only: {kinds}")));
    }
    if meta.len() == 0 || meta.len() > MAX_RECORDING_BYTES {
        return Err(refuse("The file must be between 1 byte and 2 GB"));
    }
    let maker = find(c, id)?;
    maker.check_voice_swap()?;
    let folder = c.library.new_work_folder()?;
    let recording = folder.path().join(format!("recording.{ext}"));
    std::fs::copy(&path, &recording).map_err(|e| refuse(format!("Could not read the file: {e}")))?;
    let changed = maker.clone();
    tokio::task::spawn_blocking(move || changed.swap_voice(&recording, &name))
        .await
        .map_err(|_| refuse("The recording could not be used"))??;
    Ok(maker.view())
}

/// The colours and rules of a project's brand.
async fn change_brand(c: &Gateway, request: Request) -> Reply {
    let input = read_input(request).await?;
    let project = input["project"]
        .as_str()
        .filter(|project| !project.is_empty())
        .ok_or_else(|| refuse("Give the id of a project"))?
        .to_owned();
    let colors: Option<Vec<takeworks_library::BrandColor>> = match input.get("colors") {
        Some(value) if !value.is_null() => Some(
            serde_json::from_value(value.clone())
                .map_err(|_| refuse("Colours must be a list of name, value and role"))?,
        ),
        _ => None,
    };
    let rules: Option<Vec<String>> = match input.get("rules") {
        Some(value) if !value.is_null() => {
            Some(serde_json::from_value(value.clone()).map_err(|_| refuse("Rules must be a list of short sentences"))?)
        }
        _ => None,
    };
    let brand = with_library(c, move |l| Ok(as_json(l.set_brand_style(&project, colors, rules)?)?)).await?;
    c.tell(json!({"brand": 1}));
    Ok(brand)
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn only_an_absolute_path_to_a_normal_file_is_accepted() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("clip.mp4");
        std::fs::write(&file, b"x").unwrap();
        assert!(checked_path(&json!({"path": file})).is_ok());
        let relative = file.strip_prefix("/").unwrap();
        assert!(checked_path(&json!({"path": relative})).is_err(), "a relative path is refused");
        assert!(checked_path(&json!({"path": home.path()})).is_err(), "a folder is refused");
        assert!(checked_path(&json!({"path": home.path().join("missing.mp4")})).is_err(), "a missing file is refused");
        assert!(checked_path(&json!({"path": ""})).is_err());
        #[cfg(unix)]
        {
            let link = home.path().join("link.mp4");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            let error = checked_path(&json!({"path": link})).unwrap_err().1;
            assert!(error.contains("Links are not accepted"), "{error}");
        }
    }
}
