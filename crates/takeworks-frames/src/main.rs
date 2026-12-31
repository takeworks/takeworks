//! Photographs and records a video page with the Edge or Chrome that is already on the computer.
//!
//! ```text
//! takeworks-frames inspect <web> <out> <seconds> <t,t,...>   checks the page: photos at the marks and in every scene, check.json
//! takeworks-frames photos  <web> <out> <seconds> <t,t,...>   only the photos at the marks, nothing is judged
//! takeworks-frames video   <web> <out> <seconds>             records 30 frames a second to p0.mp4.. and l.txt
//! takeworks-frames layers  <web> <out> <seconds> <k,k,...>   like video without captions, key frames at the frames k, cap.json
//! takeworks-frames <https address> <out>                   photographs a public page the user named
//! ```
//!
//! The commands and the files they write are the same as those of the macOS programs in `assets/mac`, so the
//! pipeline does not need to know which one it is running.

mod browser;
mod files;
mod inspect;
mod record;
mod video_page;
mod website;

use std::path::PathBuf;

/// What can go wrong. The text reaches the pipeline through standard error.
#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("Microsoft Edge or Google Chrome is not installed")]
    NoBrowser,
    #[error("browser: {0}")]
    Browser(String),
    #[error("{0}")]
    Page(String),
    #[error("the page took too long to open")]
    Slow,
    #[error("the footage did not come in time")]
    LateFootage,
    #[error("window.__timelines is missing")]
    NoTimeline,
    #[error("ffmpeg failed")]
    Ffmpeg,
    #[error("the page check could not be read: {0}")]
    PageCheck(String),
    #[error(transparent)]
    File(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

/// One request to look at a video page.
pub(crate) struct Job {
    web: PathBuf,
    out: PathBuf,
    seconds: f64,
    marks: String,
    width: u32,
    height: u32,
}

const FPS: f64 = 30.0;

impl Job {
    fn frames(&self) -> usize {
        (self.seconds * FPS).round() as usize
    }
}

/// `TAKEWORKS_FRAME_SIZE` is the frame size, such as `1920x1080`.
fn frame_size() -> (u32, u32) {
    std::env::var("TAKEWORKS_FRAME_SIZE")
        .ok()
        .and_then(|x| x.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1080, 1920))
}

async fn run(arguments: &[String]) -> Result<bool, Error> {
    if let [address, out] = arguments
        && (address.starts_with("https://") || address.starts_with("http://"))
    {
        println!("{}", website::photograph(address, &PathBuf::from(out)).await?);
        return Ok(true);
    }
    let [mode, web, out, seconds, rest @ ..] = arguments else { return Ok(false) };
    let Ok(seconds) = seconds.parse() else { return Ok(false) };
    let (width, height) = frame_size();
    let marks = rest.first().cloned().unwrap_or_default();
    let job = Job { web: web.into(), out: out.into(), seconds, marks, width, height };
    tokio::fs::create_dir_all(&job.out).await?;
    match mode.as_str() {
        "inspect" => inspect::inspect(&job).await?,
        "photos" => inspect::photos(&job).await?,
        "video" => record::record(job, false).await?,
        "layers" => record::record(job, true).await?,
        _ => return Ok(false),
    }
    Ok(true)
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match run(&arguments).await {
        Ok(true) => 0.into(),
        Ok(false) => {
            println!("takeworks-frames inspect|photos|video|layers <web> <out> <seconds> [marks]");
            64.into()
        }
        Err(e) => {
            eprintln!("{e}");
            2.into()
        }
    }
}
