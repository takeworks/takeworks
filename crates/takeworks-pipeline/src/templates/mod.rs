//! Work on templates that needs an agent. One job at a time, because each one is a turn of the user's plan.

mod demo;
mod learn;
mod review;

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::SystemTime,
};

use serde::Serialize;
use takeworks_library::VideoLook;
use takeworks_page::edits;
use takeworks_settings::AgentId;
use takeworks_sources::Site;
use takeworks_video::{Video, Videos};
use tokio::task::AbortHandle;

use crate::{Desk, Error, Result};

pub use review::Review;

/// What is written on the screen while a job runs.
type Say = Arc<dyn Fn(&str) + Send + Sync>;

/// How far a job is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs, reason = "the names say it")]
pub enum State {
    Running,
    Done,
    Failed,
}

/// A job as the interface shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    /// Its name.
    pub id: String,
    /// How far it is.
    #[serde(rename = "st")]
    pub state: State,
    /// `learn`, `demo` or `review`.
    #[serde(rename = "type")]
    pub kind: &'static str,
    /// What happens right now.
    #[serde(rename = "job")]
    pub step: String,
    /// The template it is about, once it has a name.
    pub slug: Option<String>,
    /// Why it failed.
    pub error: String,
    /// The text a review came back with.
    pub result: Option<Review>,
}

/// What to do.
#[derive(Debug)]
pub enum TemplateWork {
    /// Learns from a video on the web.
    LearnLink(String),
    /// Learns from a file. With `folder`, the file is temporary and goes away with it.
    LearnFile {
        /// The file.
        file: PathBuf,
        /// Its title.
        name: String,
        /// Removed at the end.
        folder: Option<tempfile::TempDir>,
    },
    /// Learns from the finished file of one of the user's videos.
    LearnVideo(String),
    /// Draws demo pictures for a template.
    Demo(String),
    /// Improves the text of a new template before it is saved.
    Review {
        /// The finished video it is made from.
        video: String,
        /// Or the template that is edited.
        slug: String,
        /// The text so far.
        look: String,
        /// The text so far.
        story: String,
        /// Who reviews. `None`: the user's choice.
        agent: Option<AgentId>,
    },
}

#[derive(Debug)]
struct Job {
    progress: Progress,
    task: Option<AbortHandle>,
}

/// The job at work, or the last one.
#[derive(Debug, Clone, Default)]
pub struct TemplateJobs(Arc<Mutex<Option<Job>>>);

impl TemplateJobs {
    fn job(&self) -> MutexGuard<'_, Option<Job>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the interface shows.
    pub fn progress(&self) -> Vec<Progress> {
        self.job().iter().map(|job| job.progress.clone()).collect()
    }

    /// Stops the job with this id, or forgets it when it is over.
    pub fn stop(&self, id: &str) {
        let mut job = self.job();
        if let Some(gone) = job.take_if(|job| job.progress.id == id)
            && let Some(task) = gone.task
        {
            task.abort();
        }
    }

    /// Starts a job. Call it inside the runtime.
    pub fn start(&self, desk: Arc<Desk>, work: TemplateWork) -> Result<()> {
        let work = Prepared::check(&desk, work)?;
        let mut job = self.job();
        if job.as_ref().is_some_and(|job| job.progress.state == State::Running) {
            return Err(Error::Busy);
        }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        let id = now.as_nanos().to_string();
        let (kind, slug) = work.describe();
        let progress = Progress {
            id: id.clone(),
            state: State::Running,
            kind,
            step: String::new(),
            slug: slug.map(str::to_owned),
            error: String::new(),
            result: None,
        };
        let jobs = self.clone();
        let task = tokio::spawn(async move {
            let say: Say = Arc::new({
                let (jobs, id) = (jobs.clone(), id.clone());
                move |step: &str| jobs.change(&id, |progress| step.clone_into(&mut progress.step))
            });
            let result = work.run(&desk, say).await;
            jobs.change(&id, |progress| match result {
                Ok(done) => {
                    progress.state = State::Done;
                    progress.slug = done.slug.or(progress.slug.take());
                    progress.result = done.review;
                }
                Err(e) => {
                    takeworks_video::diagnostic!("template job: {e}");
                    let usual = "Something went wrong with this skill. Try again";
                    progress.state = State::Failed;
                    progress.error = if e.is_for_user() { e.to_string() } else { usual.to_owned() };
                }
            });
        });
        *job = Some(Job { progress, task: Some(task.abort_handle()) });
        Ok(())
    }

    fn change(&self, id: &str, change: impl FnOnce(&mut Progress)) {
        if let Some(job) = self.job().as_mut().filter(|job| job.progress.id == id) {
            change(&mut job.progress);
        }
    }
}

/// What a job leaves behind.
#[derive(Default)]
struct Done {
    slug: Option<String>,
    review: Option<Review>,
}

/// Work that was checked, so that a refusal reaches the user at once.
enum Prepared {
    Learn(learn::From),
    Demo(String),
    Review { slug: Option<String>, material: review::Material, agent: Option<AgentId> },
}

impl Prepared {
    fn check(desk: &Desk, work: TemplateWork) -> Result<Self> {
        Ok(match work {
            TemplateWork::LearnLink(link) => {
                Site::of(&link).ok_or(Error::NotALink)?;
                Self::Learn(learn::From::Link(link))
            }
            TemplateWork::LearnFile { file, name, folder } => {
                Self::Learn(learn::From::File { file, name, _folder: folder })
            }
            TemplateWork::LearnVideo(id) => {
                let video = desk.videos.read(&id).map_err(|_| Error::NotExported)?;
                let file = desk.videos.folder(&id).join(format!("{id}.mp4"));
                if !file.is_file() {
                    return Err(Error::NotExported);
                }
                Self::Learn(learn::From::File { file, name: video.name, _folder: None })
            }
            TemplateWork::Demo(slug) => {
                desk.library.template(&slug)?.filter(|t| t.own).ok_or(Error::NotYourTemplate)?;
                Self::Demo(slug)
            }
            TemplateWork::Review { video, slug, look, story, agent } => {
                let (pictures, page) =
                    match desk.videos.read(&video).ok().filter(|v| !v.scenes.is_empty() && !v.is_at_work()) {
                        Some(video) => {
                            let shown = what_a_video_shows(&desk.videos, &video);
                            (shown.pictures.into_iter().flatten().collect(), shown.page)
                        }
                        None if desk.library.template(&slug)?.is_some_and(|t| t.own) => {
                            let page = desk.library.saved_page(&slug);
                            let page = page.and_then(|page| std::fs::read(page).ok()).unwrap_or_default();
                            (desk.library.template_pictures(&slug), String::from_utf8_lossy(&page).into_owned())
                        }
                        None => return Err(Error::NotFinished),
                    };
                if pictures.is_empty() {
                    return Err(Error::NothingToLookAt);
                }
                let slug = Some(slug).filter(|slug| !slug.is_empty());
                Self::Review { slug, material: review::Material { pictures, page, look, story }, agent }
            }
        })
    }

    fn describe(&self) -> (&'static str, Option<&str>) {
        match self {
            Self::Learn(_) => ("learn", None),
            Self::Demo(slug) => ("demo", Some(slug)),
            Self::Review { slug, .. } => ("review", slug.as_deref()),
        }
    }

    async fn run(self, desk: &Desk, say: Say) -> Result<Done> {
        let folder = desk.library.new_work_folder()?;
        match self {
            Self::Learn(from) => {
                let slug = learn::learn(desk, from, folder.path(), say).await?;
                Ok(Done { slug: Some(slug), review: None })
            }
            Self::Demo(slug) => demo::draw(desk, &slug, folder.path(), say).await.map(|()| Done::default()),
            Self::Review { material, agent, .. } => {
                let review = review::review(desk, material, agent, folder.path(), say).await?;
                Ok(Done { slug: None, review: Some(review) })
            }
        }
    }
}

/// The pictures, the page and the words of a video, without the edits made by hand.
pub fn what_a_video_shows(videos: &Videos, video: &Video) -> VideoLook {
    let shots = videos.folder(&video.id).join("shots");
    let picture = |name: &str| Some(shots.join(Path::new(name).file_name()?)).filter(|file| file.is_file());
    VideoLook {
        name: video.name.clone(),
        page: edits::remove(&videos.page(&video.id).unwrap_or_default()),
        pictures: video.scenes.iter().map(|scene| picture(&scene.picture)).collect(),
        script: video.script.clone(),
        templates: video.templates.clone(),
    }
}

/// The language templates are written in: the one of the app.
fn language(desk: &Desk) -> &'static str {
    desk.crew.language().name()
}

/// Text for a prompt. It cannot close the tag around it.
fn quoted(text: &str, max: usize) -> String {
    text.chars().take(max).collect::<String>().replace('<', " ")
}

#[cfg(all(test, unix))]
mod tests;
