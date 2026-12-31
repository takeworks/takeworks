//! Records the page in five parts at the same time.

use std::{path::Path, process::Stdio, sync::Arc};

use base64::Engine;
use serde_json::json;
use tokio::{io::AsyncWriteExt, process::Command, task::JoinSet};

use crate::{
    Error, FPS, Job,
    browser::{Browser, Page},
    files, video_page,
};

const PARTS: usize = 5;

/// Reads `textContent`: `innerText` is empty while a caption is hidden, as most are at the start.
const CAPTIONS: &str = "const said=e=>{const c=e.cloneNode(true);c.querySelectorAll('br').forEach(b=>b.replaceWith(' '));\
return c.textContent};return [...document.querySelectorAll('.clip.cap')].map(e=>({a:+e.dataset.start,\
b:+e.dataset.start+ +e.dataset.duration,s:said(e).replace(/\\s+/g,' ').trim()})).filter(c=>c.s).sort((x,y)=>x.a-y.a)";
const HIDE_CAPTIONS: &str =
    "const s=document.createElement('style');s.textContent='.cap{display:none!important}';document.head.append(s)";

/// `layered` leaves the captions out and puts key frames at the marks, so an editor can cut there without loss.
pub async fn record(job: Job, layered: bool) -> Result<(), Error> {
    let address = files::serve(job.web.clone()).await?;
    let browser = Browser::open(Some(&address)).await?;
    let result = parts(&browser, &address, Arc::new(job), layered).await;
    browser.close().await;
    result
}

async fn parts(browser: &Browser, address: &str, job: Arc<Job>, layered: bool) -> Result<(), Error> {
    let (first, ready) = video_page::open(browser, address, &job, true).await?;
    if !ready {
        return Err(Error::NoTimeline);
    }
    if layered {
        let captions = first.run(CAPTIONS, json!({})).await?;
        tokio::fs::write(job.out.join("cap.json"), captions.to_string()).await?;
    }
    let mut pages = vec![first];
    for _ in 1..PARTS {
        pages.push(video_page::open(browser, address, &job, true).await?.0);
    }
    let mut work = JoinSet::new();
    for (part, page) in pages.into_iter().enumerate() {
        let job = job.clone();
        let address = address.to_owned();
        work.spawn(async move { record_part(&page, &address, &job, part, layered).await });
    }
    while let Some(done) = work.join_next().await {
        done.map_err(|e| Error::Browser(e.to_string()))??;
    }
    let list: Vec<String> = (0..PARTS).map(|k| format!("file 'p{k}.mp4'")).collect();
    tokio::fs::write(job.out.join("l.txt"), list.join("\n")).await?;
    Ok(())
}

/// Where the key frames of one part go, in seconds from the start of that part.
fn key_frames(marks: &str, start: usize, end: usize) -> Vec<String> {
    let marks = marks.split(',').filter_map(|x| x.trim().parse::<usize>().ok());
    marks.filter(|k| *k > start && *k < end).map(|k| format!("{:.4}", (k - start) as f64 / FPS - 0.005)).collect()
}

async fn record_part(page: &Page, address: &str, job: &Job, part: usize, layered: bool) -> Result<(), Error> {
    let prepare = if layered { HIDE_CAPTIONS } else { "" };
    page.run(prepare, json!({})).await?;
    let size = job.frames().div_ceil(PARTS);
    let (start, end) = (part * size, (part + 1) * size);
    let mut ffmpeg = Command::new("ffmpeg");
    ffmpeg.args("-v error -y -f image2pipe -c:v mjpeg -r 30 -i - -vf".split(' '));
    ffmpeg.arg(format!("scale={}:{}:out_color_matrix=bt709:out_range=tv", job.width, job.height));
    ffmpeg.args("-c:v libx264 -preset fast -threads 2 -crf 20 -pix_fmt yuv420p".split(' '));
    ffmpeg.args("-colorspace bt709 -color_primaries bt709 -color_trc bt709".split(' '));
    let keys = if layered { key_frames(&job.marks, start, end) } else { Vec::new() };
    if !keys.is_empty() {
        ffmpeg.args(["-force_key_frames", &keys.join(",")]);
    }
    #[cfg(windows)]
    ffmpeg.creation_flags(0x0800_0000); // no console window
    let mut ffmpeg =
        ffmpeg.arg(job.out.join(format!("p{part}.mp4"))).stdin(Stdio::piped()).kill_on_drop(true).spawn()?;
    let mut input = ffmpeg.stdin.take().ok_or(Error::Ffmpeg)?;
    let filmed = job.web.join("frames/00001.jpg").is_file();
    for frame in start..end.min(job.frames()) {
        let picture = if filmed { film_frame(&job.web, frame + 1).await } else { String::new() };
        video_page::show(page, address, frame as f64 / FPS, &picture, prepare).await?;
        input.write_all(&page.photo(job.width, 92).await?).await.map_err(|_| Error::Ffmpeg)?;
    }
    drop(input);
    if ffmpeg.wait().await?.success() { Ok(()) } else { Err(Error::Ffmpeg) }
}

/// Frames of the user's own footage are handed to the page as text.
async fn film_frame(web: &Path, number: usize) -> String {
    let bytes = tokio::fs::read(web.join(format!("frames/{number:05}.jpg"))).await.unwrap_or_default();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::key_frames;

    #[test]
    fn key_frames_belong_to_one_part() {
        assert_eq!(key_frames("0,30,90,150,200", 60, 180), ["0.9950", "2.9950"]);
        assert!(key_frames("", 0, 100).is_empty());
    }
}
