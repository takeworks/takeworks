//! What the app does for an agent in its sandbox: photos of the page and calls to the user's tools. The program
//! the agent starts leaves a file with the wish and waits for the file with the answer.

use std::{
    convert::Infallible,
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use serde_json::Value;
use takeworks_programs::{Run, arguments};
use takeworks_video::{Sentence, Video};

use super::{Maker, voice::read_json};
use crate::{Result, text::cut, work::busy};

/// Photos at once.
const MOST: usize = 24;
/// Photos on one sheet.
const ON_A_SHEET: usize = 12;

impl Maker {
    /// Looks for wishes until it is dropped.
    pub(super) async fn run_errands(&self, web: &Path) -> Infallible {
        // a wish from a turn that was stopped is not answered any more
        for left in [".photo-in", ".call-in", ".tw-in"] {
            let _ = fs::remove_file(web.join(left));
        }
        let photos = async {
            loop {
                let wish = next(web, ".photo-in").await;
                let answer = match self.photograph(web, &cut(&wish, 400)).await {
                    Ok(answer) => answer,
                    Err(e) => format!("The pictures could not be taken: {}", cut(&e.to_string(), 300)),
                };
                reply(web, ".photo-out", &answer);
            }
        };
        let calls = async {
            loop {
                let wish = next(web, ".call-in").await;
                reply(web, ".call-out", &self.call_for_agent(&wish).await);
            }
        };
        let tools = async {
            loop {
                let wish = next(web, ".tw-in").await;
                reply(web, ".tw-out", &self.run_for_agent(&wish).await);
            }
        };
        tokio::select! {
            never = photos => never,
            never = calls => never,
            never = tools => never,
        }
    }

    /// Photos of the page at these seconds, joined into `see-1.jpg` and `see-2.jpg`. The answer is for the agent.
    async fn photograph(&self, web: &Path, wish: &str) -> Result<String> {
        let moments = moments(wish);
        if moments.is_empty() {
            let program = self.helper(self.agent()?);
            return Ok(format!("Give the seconds separated by commas, for example: {program} photo 1.2,3.5,8"));
        }
        if self.has_timeline() && self.is_from_timeline() {
            let photos = self.photograph_timeline(&moments).await?;
            let (across, width) = sheet_of(&self.video());
            let count = sheets(photos, web, across, width).await?;
            return Ok(match count {
                0 => "The timeline shows nothing at these seconds, or its files are still being copied.".into(),
                _ => told(count, across, &moments, "The app did not look for problems here."),
            });
        }
        let times = web.join("narration.json");
        if !times.is_file() {
            return Ok("There is nothing to photograph yet: the voice has to be recorded first.".into());
        }
        // the voice may be recorded again right now, so the times next to the page count
        let times: Value = read_json(&times)?;
        let sentences: Vec<Sentence> = serde_json::from_value(times["sentence"].clone()).unwrap_or_default();
        let video = Video {
            duration: times["duration"].as_f64().unwrap_or_default(),
            script: sentences.into_iter().map(|sentence| sentence.text).collect(),
            aspect: times["aspect"].as_str().map(str::to_owned),
            ..self.video()
        };
        let (across, width) = sheet_of(&video);
        let shots = self.look(video, moments.clone()).await?;
        let count = sheets(shots.photos("s-m")?, web, across, width).await?;
        let problems = if shots.problems.is_empty() {
            "No problems found".to_owned()
        } else {
            let problems: Vec<_> = shots.problems.iter().take(30).cloned().collect();
            format!("Problems found:\n- {}", problems.join("\n- "))
        };
        Ok(told(count, across, &moments, &problems))
    }
}

/// How many pictures of this video go in a row, and how wide each is.
fn sheet_of(video: &Video) -> (usize, u32) {
    let frame = video.frame();
    match (frame.width, frame.height) {
        (_, height) if height > 1500 => (6, 360),
        (width, _) if width > 1500 => (3, 640),
        _ => (4, 480),
    }
}

fn told(count: usize, across: usize, moments: &[f64], problems: &str) -> String {
    let names: Vec<_> = (1..=count.div_ceil(ON_A_SHEET)).map(|i| format!("see-{i}.jpg")).collect();
    format!(
        "Took {count} pictures, open {} (left to right, top to bottom, {across} in a row): {moments:?}\n{problems}",
        names.join(" and ")
    )
}

/// The seconds in a wish. Anything else in it is ignored.
fn moments(wish: &str) -> Vec<f64> {
    let numbers: String = wish.chars().map(|c| if c.is_whitespace() { ',' } else { c }).collect();
    let numbers: String = numbers.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    let numbers: Result<Vec<f64>, _> = numbers.split(',').filter(|n| !n.is_empty()).map(str::parse).collect();
    numbers.unwrap_or_default().into_iter().take(MOST).collect()
}

/// Joins the photos into sheets next to the page. The answer is how many photos there are.
async fn sheets(photos: Vec<PathBuf>, web: &Path, across: usize, width: u32) -> Result<usize> {
    let web = web.to_owned();
    busy(move |stop| {
        for file in fs::read_dir(&web)?.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if name.starts_with("see-") && name.ends_with(".jpg") && !name.starts_with("see-old") {
                let is_sheet = name.trim_start_matches("see-").trim_end_matches(".jpg").parse::<u32>().is_ok();
                if is_sheet {
                    fs::remove_file(file.path())?;
                }
            }
        }
        for (i, sheet) in photos.chunks(ON_A_SHEET).enumerate() {
            let count = sheet.len();
            let mut words = Vec::new();
            for photo in sheet {
                words.extend(arguments!["-i", photo]);
            }
            let inputs: String = (0..count).map(|i| format!("[{i}]")).collect();
            let join = if count > 1 { format!("{inputs}concat=n={count}:v=1,") } else { "[0]".into() };
            let (columns, rows) = (across.min(count), count.div_ceil(across));
            let filter = format!("{join}scale={width}:-1,tile={columns}x{rows}:padding=8");
            words.extend(arguments!["-filter_complex", filter, "-frames:v", "1"]);
            words.push(web.join(format!("see-{}.jpg", i + 1)).into());
            Run::ffmpeg(words).wait(stop)?;
        }
        Ok(photos.len())
    })
    .await
}

/// Waits for a wish and takes it away.
async fn next(web: &Path, name: &str) -> String {
    let file = web.join(name);
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        if let Ok(wish) = fs::read(&file) {
            let _ = fs::remove_file(&file);
            return String::from_utf8_lossy(&wish).into_owned();
        }
    }
}

/// The program waits for the file under its own name, so it never reads half an answer.
fn reply(web: &Path, name: &str, answer: &str) {
    let draft = web.join(format!("{name}.part"));
    if let Err(e) = fs::write(&draft, answer).and_then(|()| fs::rename(&draft, web.join(name))) {
        takeworks_video::diagnostic!("an agent got no answer: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_count_in_a_wish() {
        assert_eq!(moments("1.2,3.5 , 8\n"), [1.2, 3.5, 8.0]);
        assert_eq!(moments("1; rm -rf /"), [1.0]);
        assert!(moments("now").is_empty() && moments("1.2.3").is_empty());
        assert_eq!(moments(&"1,".repeat(50)).len(), MOST);
    }
}
