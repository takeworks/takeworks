//! Commands that make a template: from a video on the web, from a file, or from one of the user's videos.
use axum::{body::Body, extract::Request, http::StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_library::TemplateChoice;
use takeworks_pipeline::{Error, TemplateWork, what_a_video_shows};
use takeworks_settings::AgentId;

use crate::{
    commands::{Refusal, Reply, bad_request, with_library},
    gateway::Gateway,
    upload::Upload,
};

const MAX_VIDEO_BYTES: u64 = 1_000_000_000;
const VIDEO_FILES: [&str; 5] = ["mp4", "mov", "m4v", "webm", "mkv"];

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        if e.is_for_user() {
            let status = if matches!(e, Error::NotALink) { StatusCode::BAD_REQUEST } else { StatusCode::CONFLICT };
            return Self(status, e.to_string());
        }
        takeworks_video::diagnostic!("{e:?}");
        Self(StatusCode::INTERNAL_SERVER_ERROR, "The app hit an unexpected error. Try again".into())
    }
}

#[derive(Deserialize)]
#[serde(default)]
#[derive(Default)]
struct Order {
    stop: Option<String>,
    review: Option<ReviewOrder>,
    video: Option<String>,
    demo: Option<String>,
    url: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct ReviewOrder {
    agent: Option<String>,
    video: Option<String>,
    slug: Option<String>,
    look: Option<String>,
    story: Option<String>,
}

/// Starts or stops a job, and answers with what the interface shows.
pub async fn jobs(c: &Gateway, input: Value) -> Reply {
    let order: Order = serde_json::from_value(input).map_err(|_| bad_request())?;
    let is_set = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    let work = if let Some(id) = order.stop.filter(|id| !id.is_empty()) {
        c.template_jobs.stop(&id);
        return Ok(json!(c.template_jobs.progress()));
    } else if let Some(review) = order.review {
        TemplateWork::Review {
            agent: review.agent.as_deref().and_then(AgentId::parse),
            video: review.video.unwrap_or_default(),
            slug: review.slug.unwrap_or_default(),
            look: review.look.unwrap_or_default(),
            story: review.story.unwrap_or_default(),
        }
    } else if is_set(&order.video) {
        TemplateWork::LearnVideo(order.video.unwrap_or_default())
    } else if is_set(&order.demo) {
        TemplateWork::Demo(order.demo.unwrap_or_default())
    } else {
        TemplateWork::LearnLink(order.url.unwrap_or_default().trim().chars().take(500).collect())
    };
    c.template_jobs.start(c.desk.clone(), work)?;
    Ok(json!(c.template_jobs.progress()))
}

/// A video dropped on the app to learn from, sent as the request body.
pub async fn upload(c: &Gateway, r: Request<Body>) -> Reply {
    let mut file = Upload::of(r)?;
    let result = store(c, &mut file).await;
    if result.is_err() {
        file.drain().await;
    }
    c.template_jobs.start(c.desk.clone(), result?)?;
    Ok(json!(c.template_jobs.progress()))
}

async fn store(c: &Gateway, file: &mut Upload) -> Result<TemplateWork, Refusal> {
    let extension = file.extension();
    if !VIDEO_FILES.contains(&extension.as_str()) {
        return Err(Refusal(StatusCode::BAD_REQUEST, "Video files only: mp4, mov, m4v, webm, mkv".into()));
    }
    let folder = c.library.new_work_folder()?;
    let path = folder.path().join(format!("video.{extension}"));
    file.save(&path, MAX_VIDEO_BYTES, "The file is empty or larger than 1 GB").await?;
    let name = file.about.name.rsplit_once('.').map(|(stem, _)| stem.trim().to_owned()).unwrap_or_default();
    Ok(TemplateWork::LearnFile { file: path, name, folder: Some(folder) })
}

/// What saving a finished video as a template would keep, for the user to read and change first.
pub async fn draft(c: &Gateway, video: String) -> Reply {
    let videos = c.desk.videos.clone();
    with_library(c, move |_| Ok(json!(what_a_video_shows(&videos, &finished(&videos, &video)?).draft()))).await
}

/// Saves a finished video as a template.
pub async fn save_video(c: &Gateway, input: Value) -> Reply {
    let videos = c.desk.videos.clone();
    let text = |key: &str| input[key].as_str().unwrap_or_default().to_owned();
    let video = text("from_video");
    let choice = TemplateChoice {
        slug: text("slug"),
        name: text("name"),
        description: text("description"),
        look: text("look"),
        story: text("story"),
        // pairs that are not two texts are left out, like colours that are not colours
        colours: input["colours"].as_array().map(|pairs| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            let pairs = pairs.iter().filter_map(Value::as_array).filter(|pair| pair.len() == 2);
            pairs.map(|pair| (text(&pair[0]), text(&pair[1]))).collect()
        }),
        keep_look: input["keep_visuals"] == true,
        keep_story: input["keep_story"] == true,
        cover: input["cover"].as_u64().and_then(|scene| usize::try_from(scene).ok()).unwrap_or_default(),
    };
    with_library(c, move |library| {
        let shown = what_a_video_shows(&videos, &finished(&videos, &video)?);
        let slug = library.save_video_as_template(&shown, &choice)?;
        Ok(json!({"slug": slug, "ds": library.templates()?}))
    })
    .await
}

fn finished(videos: &takeworks_video::Videos, id: &str) -> Result<takeworks_video::Video, Refusal> {
    Ok(videos.read(id).ok().filter(takeworks_video::Video::is_finished).ok_or(Error::NotFinished)?)
}
