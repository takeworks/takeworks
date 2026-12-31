//! Checks a video page before it is recorded: photos, empty stretches, broken code and text nobody can read.

use std::{collections::BTreeMap, sync::Arc};

use serde_json::{Value, json};
use tokio::task::JoinSet;

use crate::{
    Error, FPS, Job,
    browser::{Browser, Page},
    files, video_page,
};

const SCENES: &str = "return [...document.querySelectorAll('.clip[data-label]')].map(e=>({name:e.dataset.label,\
a:+e.dataset.start,b:+e.dataset.start+ +e.dataset.duration})).sort((x,y)=>x.a-y.a)";
const TRY_FRAMES: &str = "const r=[];for(let j=a;j<b;j++)try{__twShow(j/30)}catch(e){r.push([j,String(e&&e.message||e).slice(0,200)])}return r";

/// What one page saw: the text at each moment, the frames that broke, and the errors it collected.
struct Seen {
    text: Vec<(usize, Value)>,
    broken: Vec<(usize, String)>,
    late: Vec<f64>,
    errors: Vec<String>,
}

/// The problems, in the order they were found and without repeats.
#[derive(Default)]
struct Problems(Vec<String>);

impl Problems {
    fn add(&mut self, text: String) {
        if !self.0.contains(&text) {
            self.0.push(text);
        }
    }
}

/// Writes `check.json` and the photos.
pub async fn inspect(job: &Job) -> Result<(), Error> {
    let address = files::serve(job.web.clone()).await?;
    let browser = Browser::open(Some(&address)).await?;
    let result = check(&browser, &address, job).await;
    browser.close().await;
    tokio::fs::write(job.out.join("check.json"), result?.to_string()).await?;
    Ok(())
}

/// Writes a photo of the page at each of the marks.
pub async fn photos(job: &Job) -> Result<(), Error> {
    let address = files::serve(job.web.clone()).await?;
    let browser = Browser::open(Some(&address)).await?;
    let result = photos_of(&browser, &address, job).await;
    browser.close().await;
    result
}

async fn photos_of(browser: &Browser, address: &str, job: &Job) -> Result<(), Error> {
    let (page, _) = video_page::open(browser, address, job, false).await?;
    for (i, at) in job.marks.split(',').filter_map(|x| x.trim().parse().ok()).enumerate() {
        video_page::show(&page, address, at, "", "").await?;
        tokio::fs::write(job.out.join(format!("s-m{i:02}.jpg")), photo(&page, job.width).await?).await?;
    }
    Ok(())
}

/// A small one, as the scene list shows it.
async fn photo(page: &Page, width: u32) -> Result<Vec<u8>, Error> {
    page.photo((450.0 * f64::from(width) / 1080.0).round() as u32, 85).await
}

/// The page check shared with the recorder for macOS, so both judge a page the same way.
async fn page_check() -> Result<String, Error> {
    let file = std::env::var_os("TAKEWORKS_PAGE_CHECK").ok_or_else(|| Error::PageCheck("no file".into()))?;
    let code = tokio::fs::read_to_string(&file).await.map_err(|e| Error::PageCheck(e.to_string()))?;
    let start = code.find("\n() =>").ok_or_else(|| Error::PageCheck("unexpected contents".into()))?;
    Ok(format!("return ({})()", code[start..].trim()))
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_owned)).collect()
}

async fn check(browser: &Browser, address: &str, job: &Job) -> Result<Value, Error> {
    let checker: Arc<str> = page_check().await?.into();
    let mut problems = Problems::default();
    let (first, ready) = video_page::open(browser, address, job, false).await?;
    if !ready {
        strings(&first.run("return __problems", json!({})).await?).into_iter().for_each(|x| problems.add(x));
        problems.add("window.__timelines is missing".into());
        return Ok(json!({"scenes": [], "text": [], "problems": problems.0}));
    }
    let scenes = first.run(SCENES, json!({})).await?;
    let spans: Vec<(f64, f64)> =
        scenes.as_array().into_iter().flatten().map(|c| (number(c, "a"), number(c, "b"))).collect();
    gaps(&spans, job.seconds, &mut problems);

    let marks: Vec<f64> = job.marks.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    let times: Arc<[f64]> = marks.iter().copied().chain(middles(&spans, job.seconds)).collect();
    let workers = times.len().clamp(1, 4);
    let mut pages = vec![first];
    while pages.len() < workers {
        pages.push(video_page::open(browser, address, job, false).await?.0);
    }
    let mut work = JoinSet::new();
    for (k, page) in pages.into_iter().enumerate() {
        let part = Part {
            address: address.to_owned(),
            k,
            workers,
            marks: marks.len(),
            times: times.clone(),
            checker: checker.clone(),
        };
        let (out, frames, width) = (job.out.clone(), job.frames(), job.width);
        work.spawn(async move { look(&page, part, &out, frames, width).await });
    }
    let mut text = BTreeMap::new();
    let mut broken: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut late = Vec::new();
    while let Some(done) = work.join_next().await {
        let seen = done.map_err(|e| Error::Browser(e.to_string()))??;
        text.extend(seen.text);
        late.extend(seen.late);
        seen.broken.into_iter().for_each(|(frame, message)| broken.entry(message).or_default().push(frame));
        seen.errors.into_iter().for_each(|x| problems.add(x));
    }
    broken_frames(broken, &mut problems);
    late_footage(late, &mut problems);
    let safe = std::env::var("TAKEWORKS_KEEP_CLEAR").is_ok_and(|x| x == "1");
    let text = unreadable(&text, &times, safe, &mut problems);
    Ok(json!({"scenes": scenes, "text": text, "problems": problems.0}))
}

fn number(value: &Value, key: &str) -> f64 {
    value[key].as_f64().unwrap_or(0.0)
}

fn gaps(spans: &[(f64, f64)], seconds: f64, problems: &mut Problems) {
    if spans.is_empty() {
        problems.add("no scene has a data-label".into());
    }
    let mut end = 0.0_f64;
    for (a, b) in spans {
        if *a > end + 0.05 {
            problems.add(format!("nothing on screen from second {end:.1} to {a:.1}"));
        }
        end = end.max(*b);
    }
    if end < seconds - 0.1 {
        problems.add(format!("the last scene ends at second {end:.1}, the video is {seconds:.1} long"));
    }
}

/// A moment a little past the middle of each scene, when everything has come in.
fn middles(spans: &[(f64, f64)], seconds: f64) -> Vec<f64> {
    let next = |i: usize| spans.get(i + 1).map_or(spans[i].1, |x| x.0);
    spans.iter().enumerate().map(|(i, (a, _))| (seconds - 0.05).min(a + (next(i) - a) * 0.6)).collect()
}

struct Part {
    address: String,
    k: usize,
    workers: usize,
    marks: usize,
    times: Arc<[f64]>,
    checker: Arc<str>,
}

async fn look(page: &Page, part: Part, out: &std::path::Path, frames: usize, width: u32) -> Result<Seen, Error> {
    let mut seen = Seen { text: Vec::new(), broken: Vec::new(), late: Vec::new(), errors: Vec::new() };
    for i in (part.k..part.times.len()).step_by(part.workers) {
        match video_page::show(page, &part.address, part.times[i], "", "").await {
            Err(Error::LateFootage) => seen.late.push(part.times[i]), // the words can still be judged
            other => other?,
        }
        seen.text.push((i, page.run(&part.checker, json!({})).await?));
        let photo = photo(page, width).await?;
        let name = if i < part.marks { format!("s-m{i:02}.jpg") } else { format!("s-c{:02}.jpg", i - part.marks) };
        tokio::fs::write(out.join(name), photo).await?;
    }
    // every frame is tried without a photo, so an error in only a few of them shows up now and not while exporting
    let size = frames.div_ceil(part.workers);
    let end = frames.min((part.k + 1) * size);
    for a in (part.k * size..end).step_by(30) {
        let failed = page.run(TRY_FRAMES, json!({"a": a, "b": end.min(a + 30)})).await?;
        for f in failed.as_array().into_iter().flatten() {
            if let (Some(frame), Some(message)) = (f[0].as_u64(), f[1].as_str()) {
                seen.broken.push((frame as usize, message.to_owned()));
            }
        }
    }
    seen.errors = strings(&page.run("return __problems", json!({})).await?);
    Ok(seen)
}

fn broken_frames(broken: BTreeMap<String, Vec<usize>>, problems: &mut Problems) {
    let mut all: Vec<_> = broken.into_iter().collect();
    all.iter_mut().for_each(|(_, frames)| frames.sort_unstable());
    all.sort_by_key(|(_, frames)| frames[0]);
    for (message, frames) in all {
        let (a, b) = (frames[0] as f64 / FPS, frames[frames.len() - 1] as f64 / FPS);
        let count = frames.len();
        problems.add(format!("code error while drawing, from second {a:.2} to {b:.2} ({count} frames): {message}"));
    }
}

fn late_footage(mut late: Vec<f64>, problems: &mut Problems) {
    if !late.is_empty() {
        late.sort_by(f64::total_cmp);
        let at: Vec<_> = late.iter().map(|t| format!("{t:.1}")).collect();
        let (why, at) = (Error::LateFootage, at.join(", "));
        problems.add(format!(
            "{why} for the photo at second {at}: it may be black or show another moment, the page itself is fine"
        ));
    }
}

/// Lists all the text with its time, and reports what is cut off, covered or too small.
fn unreadable(seen: &BTreeMap<usize, Value>, times: &[f64], safe: bool, problems: &mut Problems) -> Vec<Value> {
    let mut text = Vec::new();
    let mut found: Vec<(String, String, Vec<String>)> = Vec::new();
    for (i, lines) in seen {
        let t = times[*i];
        for line in lines.as_array().into_iter().flatten() {
            let words = line["s"].as_str().unwrap_or_default();
            text.push(json!({"t": (t * 100.0).round() / 100.0, "s": words}));
            let is = |key: &str| line[key].as_bool() == Some(true);
            let area = line["area"].as_str().unwrap_or_default();
            let checks = [
                (is("cut"), "is cut off at the edge of the frame"),
                (is("covered"), "is covered by another shape"),
                (is("small"), "is too small to read on a phone"),
                (safe && !area.is_empty(), area),
            ];
            for (_, problem) in checks.iter().filter(|x| x.0) {
                match found.iter_mut().find(|x| x.0 == *problem && x.1 == words) {
                    Some(old) => old.2.push(format!("{t:.1}")),
                    None => found.push(((*problem).to_owned(), words.to_owned(), vec![format!("{t:.1}")])),
                }
            }
        }
    }
    for (problem, words, at) in found {
        let words: String = words.chars().take(40).collect();
        problems.add(format!("the text \"{words}\" {problem} (second {})", at[..at.len().min(3)].join(", ")));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_empty_stretches() {
        let mut p = Problems::default();
        gaps(&[(0.0, 2.0), (3.0, 5.0)], 8.0, &mut p);
        assert_eq!(
            p.0,
            ["nothing on screen from second 2.0 to 3.0", "the last scene ends at second 5.0, the video is 8.0 long"]
        );
    }

    #[test]
    fn says_which_photos_miss_their_footage() {
        let mut p = Problems::default();
        late_footage(Vec::new(), &mut p);
        assert!(p.0.is_empty());
        late_footage(vec![8.0, 3.04], &mut p);
        assert!(p.0[0].starts_with("the footage did not come in time for the photo at second 3.0, 8.0:"));
    }

    #[test]
    fn looks_past_the_middle_of_each_scene() {
        let m = middles(&[(0.0, 2.0), (2.0, 4.0)], 3.0);
        assert!((m[0] - 1.2).abs() < 1e-9 && (m[1] - 2.95).abs() < 1e-9);
    }

    #[test]
    fn groups_unreadable_text() {
        let line = json!([{"s": "Hello", "cut": true, "covered": false, "small": false, "area": "low"}]);
        let seen = BTreeMap::from([(0, line.clone()), (1, line)]);
        let mut p = Problems::default();
        assert_eq!(unreadable(&seen, &[1.0, 2.0], false, &mut p).len(), 2);
        assert_eq!(p.0, ["the text \"Hello\" is cut off at the edge of the frame (second 1.0, 2.0)"]);
        unreadable(&seen, &[1.0, 2.0], true, &mut p);
        assert_eq!(p.0.len(), 2);
    }
}
