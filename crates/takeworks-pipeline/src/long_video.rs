//! A long video of somebody talking becomes several vertical videos.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::Deserialize;
use takeworks_clips::{Clip, ClipPlan, Film, Fonts, Scene, Style, Word, question, read_plans, words};
use takeworks_programs::{Run, Stop, arguments};
use takeworks_speech::Recognizer;

use crate::{Ask, Camera, Crew, Error, Result, Spent, work::busy};

/// How often the agent may answer.
const TRIES: usize = 3;

/// Everything this work needs.
#[derive(Debug)]
pub struct LongVideo<'a> {
    /// Who picks the parts.
    pub crew: &'a Crew,
    /// Hears the speech.
    pub recognizer: &'a Recognizer,
    /// Knows the programs that find faces and the speaker.
    pub camera: &'a Camera,
    /// The folder with the fonts.
    pub fonts: &'a Path,
}

/// What to make.
#[derive(Debug, Clone)]
pub struct Wish {
    /// The long video.
    pub source: PathBuf,
    /// Where the files go. What was heard, seen and picked is kept there for the next time.
    pub folder: PathBuf,
    /// How many parts to pick.
    pub count: usize,
    /// Every part is made once in each style.
    pub styles: Vec<Style>,
    /// Make only these parts, counted from 1. Empty: all of them.
    pub only: Vec<usize>,
}

/// A finished vertical video.
#[derive(Debug, Clone, PartialEq)]
pub struct Made {
    /// The file.
    pub file: PathBuf,
    /// Seconds.
    pub duration: f64,
    /// Its style.
    pub style: Style,
    /// Its title.
    pub title: String,
    /// Why the agent picked this part.
    pub reason: String,
}

impl LongVideo<'_> {
    /// Makes the videos. `tell` hears what happens. Dropping the future stops the work.
    pub async fn make(&self, wish: Wish, tell: impl Fn(&str)) -> Result<Vec<Made>> {
        let work = wish.folder.join("build");
        fs::create_dir_all(&work)?;
        tell("Listening and looking for faces");
        let (recognizer, source, folder) = (self.recognizer.clone(), wish.source.clone(), work.clone());
        let heard = busy(move |stop| hear(&recognizer, &source, &folder, stop));
        let (camera, source) = (self.camera.clone(), wish.source.clone());
        let seen = busy(move |stop| look(&camera, &source, &work, stop));
        let (words, scene) = tokio::try_join!(heard, seen)?;
        let plans = self.pick(&words, &wish, &tell).await?;
        tell("Making the videos");
        let (camera, fonts) = (self.camera.clone(), self.fonts.to_owned());
        busy(move |stop| {
            let finder = camera.speaker_finder(stop)?;
            draw(&wish, &plans, &words, &scene, &fonts, finder, stop)
        })
        .await
    }

    /// The parts, from the last time or from the agent.
    async fn pick(&self, words: &[Word], wish: &Wish, tell: &impl Fn(&str)) -> Result<Vec<ClipPlan>> {
        let file = wish.folder.join("clips.json");
        if let Some(plans) = kept(&file) {
            return Ok(plans);
        }
        tell(&format!("The agent reads {} words and picks {} parts", words.len(), wish.count));
        let ask = Ask { effort: "medium", patience: Duration::from_secs(400), ..Ask::default() };
        let (asked, spent) = (question(wish.count, words), Spent::default());
        let mut note = String::new();
        for _ in 0..TRIES {
            let prompt = format!("Answer directly in words, use no tools.\n\n{asked}{note}");
            let said = self.crew.ask(&ask, &prompt, &spent).await?.text;
            match read_plans(&said, wish.count, words) {
                Ok(plans) => {
                    keep(&file, &plans)?;
                    return Ok(plans);
                }
                Err(wrong) => note = format!("\n\n{wrong}"),
            }
        }
        Err(Error::NoParts(note.trim().to_owned()))
    }
}

/// Something that was written down the last time.
fn kept<T: for<'a> Deserialize<'a>>(file: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(file).ok()?).ok()
}

fn keep(file: &Path, what: &impl serde::Serialize) -> Result<()> {
    Ok(fs::write(file, serde_json::to_vec(what).map_err(io::Error::from)?)?)
}

fn hear(recognizer: &Recognizer, source: &Path, work: &Path, stop: &Stop) -> Result<Vec<Word>> {
    let file = work.join("words.json");
    if let Some(words) = kept(&file) {
        return Ok(words);
    }
    let sound = work.join("sound.wav");
    let mut convert = arguments!["-i", source, "-map", "0:a:0", "-ar", "16000", "-ac", "1"];
    // a little silence at both ends, so that no word is missed
    convert.extend(arguments!["-af", "adelay=300,apad=pad_dur=0.5", &sound]);
    Run::ffmpeg(convert).wait(stop)?;
    let words = words(recognizer.words(&sound, "auto", stop)?)?;
    keep(&file, &words)?;
    Ok(words)
}

fn look(camera: &Camera, source: &Path, work: &Path, stop: &Stop) -> Result<Scene> {
    let file = work.join("scene.json");
    if let Some(scene) = kept(&file) {
        return Ok(scene);
    }
    let scene = match camera.largest_face_finder(stop)? {
        Some(program) => {
            let words = arguments![source, "2"];
            let printed = Run::new(program, words).patience(Duration::from_secs(3600)).wait(stop)?.output;
            Scene::read(&printed)
        }
        // without faces the middle of the picture is shown
        None => measure(source, stop)?,
    };
    let scene = scene.ok_or(takeworks_clips::Error::NoPicture)?;
    keep(&file, &scene)?;
    Ok(scene)
}

/// The size and the length of a video.
fn measure(source: &Path, stop: &Stop) -> Result<Option<Scene>> {
    let shown = "stream=width,height:stream_side_data=rotation:format=duration";
    let words = arguments!["-v", "error", "-select_streams", "v:0", "-show_entries", shown, "-of", "json", source];
    let about: serde_json::Value =
        serde_json::from_slice(&Run::new("ffprobe", words).wait(stop)?.output).unwrap_or_default();
    let stream = &about["streams"][0];
    let duration = about["format"]["duration"].as_str().and_then(|seconds| seconds.parse().ok());
    let (Some(width), Some(height), Some(duration)) = (stream["width"].as_f64(), stream["height"].as_f64(), duration)
    else {
        return Ok(None);
    };
    let sides = stream["side_data_list"].as_array().into_iter().flatten();
    let is_turned = sides.filter_map(|side| side["rotation"].as_f64()).any(|degrees| degrees.abs() % 180.0 == 90.0);
    let (width, height) = if is_turned { (height, width) } else { (width, height) };
    Ok(Some(Scene::plain(width, height, duration)))
}

/// Draws every part in every style, three at a time.
fn draw(
    wish: &Wish,
    plans: &[ClipPlan],
    words: &[Word],
    scene: &Scene,
    fonts: &Path,
    finder: Option<PathBuf>,
    stop: &Stop,
) -> Result<Vec<Made>> {
    let fonts = Fonts::read(fonts)?;
    let mut jobs = Vec::new();
    for (n, plan) in plans.iter().enumerate() {
        if !wish.only.is_empty() && !wish.only.contains(&(n + 1)) {
            continue;
        }
        // plans from the last time may have been changed by hand
        let clip = Clip::new(plan, words, scene, &fonts)
            .ok_or_else(|| Error::NoParts(takeworks_clips::mistakes(plan, words).join("; ")))?;
        for &style in &wish.styles {
            let file = wish.folder.join(format!("{}-{}-{}.mp4", n + 1, file_name(&plan.title), style.name()));
            jobs.push((clip.clone(), plan, style, file));
        }
    }
    let mut made = Vec::new();
    for three in jobs.chunks(3) {
        let results: Vec<Result<()>> = std::thread::scope(|scope| {
            let (fonts, finder, source) = (&fonts, &finder, &wish.source);
            let start = |(clip, _, style, file): &'_ (Clip, &ClipPlan, Style, PathBuf)| {
                let film = Film { source, clip, style: *style, fonts, finder: finder.clone() };
                film.write(file, stop).map_err(Error::from)
            };
            let running: Vec<_> = three.iter().map(|job| scope.spawn(move || start(job))).collect();
            let broken = |_| Err(Error::Io(io::Error::other("the drawing broke off")));
            running.into_iter().map(|job| job.join().unwrap_or_else(broken)).collect()
        });
        for (result, (clip, plan, style, file)) in results.into_iter().zip(three) {
            result?;
            made.push(Made {
                file: file.clone(),
                duration: clip.duration(),
                style: *style,
                title: plan.title.clone(),
                reason: plan.reason.clone(),
            });
        }
    }
    Ok(made)
}

/// A title as a part of a file name: small letters, digits and hyphens.
fn file_name(title: &str) -> String {
    let mut name = String::new();
    for letter in title.to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            name.push(letter);
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
    }
    name.trim_end_matches('-').chars().take(40).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_become_file_names() {
        assert_eq!(file_name("  120 plants: lost? "), "120-plants-lost");
        assert_eq!(file_name("Vì sao"), "v-sao");
        assert_eq!(file_name(&"ab ".repeat(30)).len(), 40);
    }
}
