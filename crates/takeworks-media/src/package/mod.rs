//! A finished video as a folder to go on with in another editor: every scene without captions, the
//! voice, the music and the effects apart, captions as text, and a timeline that puts it all together.

mod timeline;
mod xml;

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use serde::{Deserialize, Serialize};
use takeworks_library::slug;
use takeworks_programs::{Run, Stop, arguments};
use takeworks_sound::{Stem, split_mix};

use self::timeline::{Part, Timeline};
use crate::{Error, Result, Size, remove_folder};

/// Frames in a second.
const RATE: f64 = 30.0;

/// The language of the names in the package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[allow(missing_docs, reason = "the names say it")]
pub enum PackageLanguage {
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
}

/// Names of folders and files, and the page that explains them.
struct Names {
    package: &'static str,
    scenes: &'static str,
    sounds: &'static str,
    captions: &'static str,
    guide: &'static str,
    guide_text: &'static str,
    scene: &'static str,
}

impl PackageLanguage {
    fn names(self) -> Names {
        match self {
            Self::English => Names {
                package: "edit-package",
                scenes: "scenes",
                sounds: "audio",
                captions: "subtitles.srt",
                guide: "READ-ME-FIRST.txt",
                guide_text: include_str!("guide.en.txt"),
                scene: "Scene",
            },
            Self::Vietnamese => Names {
                package: "dung-tiep",
                scenes: "canh",
                sounds: "tieng",
                captions: "phu-de.srt",
                guide: "DOC-TRUOC.txt",
                guide_text: include_str!("guide.vi.txt"),
                scene: "Cảnh",
            },
        }
    }

    /// The name of a track, and its file.
    fn stem(self, stem: Stem) -> (&'static str, &'static str) {
        match (self, stem) {
            (Self::English, Stem::Voice) => ("Voice", "voice.wav"),
            (Self::English, Stem::Music) => ("Music", "music.wav"),
            (Self::English, Stem::Effects) => ("Sound effects", "sound-effects.wav"),
            (Self::English, Stem::Everything) => ("Audio", "full-mix.wav"),
            (Self::Vietnamese, Stem::Voice) => ("Giọng", "giong.wav"),
            (Self::Vietnamese, Stem::Music) => ("Nhạc", "nhac.wav"),
            (Self::Vietnamese, Stem::Effects) => ("Tiếng động", "tieng-dong.wav"),
            (Self::Vietnamese, Stem::Everything) => ("Tiếng", "tieng-da-tron.wav"),
        }
    }
}

/// A scene of the video.
#[derive(Debug, Clone, Deserialize)]
pub struct PackageScene {
    /// Its first second.
    #[serde(rename = "a")]
    pub start: f64,
    /// Its name.
    pub name: String,
}

/// What to pack.
#[derive(Debug)]
pub struct Package {
    /// The folder of the video.
    pub video: PathBuf,
    /// Its id, for a title that has no letters.
    pub id: String,
    /// Its title.
    pub name: String,
    /// Its length in seconds.
    pub duration: f64,
    /// Its size.
    pub frame: Size,
    /// Its scenes.
    pub scenes: Vec<PackageScene>,
    /// The language of the names.
    pub language: PackageLanguage,
    /// The program that draws the frames of a page.
    pub recorder: PathBuf,
    /// Variables the recorder needs.
    pub recorder_settings: Vec<(String, String)>,
}

/// What was packed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Packaged {
    /// The new folder in the folder of the video.
    pub folder: String,
    /// How many scenes there are.
    pub scenes: usize,
    /// The names of the sound tracks.
    pub audio: Vec<&'static str>,
    /// How many captions there are.
    pub captions: usize,
    /// Its size in megabytes.
    #[serde(rename = "mb")]
    pub megabytes: f64,
}

/// One caption on the page.
#[derive(Debug, Deserialize)]
struct Caption {
    #[serde(rename = "a")]
    start: f64,
    #[serde(rename = "b")]
    end: f64,
    #[serde(rename = "s")]
    text: String,
}

/// Removes the folder with unfinished work.
struct Workshop(PathBuf);

impl Drop for Workshop {
    fn drop(&mut self) {
        let _ = remove_folder(&self.0);
    }
}

fn frame(seconds: f64) -> u64 {
    (seconds * RATE).round_ties_even().max(0.0) as u64
}

impl Package {
    /// Writes a new folder. Older packages stay: the user may be working in them. `say` hears what is
    /// being done.
    pub fn write(&self, stop: &Stop, say: &dyn Fn(&str)) -> Result<Packaged> {
        let names = self.language.names();
        let shop = Workshop(self.video.join("package.part"));
        remove_folder(&shop.0)?;
        // a copy, so an agent may change the page meanwhile
        copy_folder(&self.video.join("web"), &shop.0.join("web"))?;
        let result = shop.0.join("result");
        fs::create_dir_all(result.join(names.scenes))?;
        fs::create_dir_all(result.join(names.sounds))?;

        let length = frame(self.duration);
        let mut cuts: Vec<u64> = self.scenes.iter().map(|scene| frame(scene.start)).collect();
        cuts.retain(|cut| (1..length).contains(cut));
        cuts.sort_unstable();
        cuts.dedup();
        say("Recording again without captions");
        self.record(&shop.0, &cuts, stop)?;
        say("Cutting scenes");
        let scenes = self.cut(&shop.0, &result, &cuts, stop)?;
        say("Separating voice and music");
        let sound_file = |stem| result.join(names.sounds).join(self.language.stem(stem).1);
        let stems = split_mix(&self.video.join("build"), sound_file, stop)?;
        let audio = stems.iter().map(|(stem, _)| self.language.stem(*stem).0).collect();
        let sounds: Vec<(Part, usize)> = stems
            .into_iter()
            .map(|(stem, channels)| {
                let (name, file) = self.language.stem(stem);
                (Part { name: name.to_owned(), file: format!("{}/{file}", names.sounds) }, channels)
            })
            .collect();

        let captions: Vec<Caption> = serde_json::from_slice(&fs::read(shop.0.join("frames/cap.json"))?)?;
        if !captions.is_empty() {
            fs::write(result.join(names.captions), subtitles(&captions))?;
        }
        let is_free = |folder: &String| !self.video.join(folder).exists();
        let folder = (1..).map(|i| format!("{}-{i}", names.package)).find(is_free).unwrap_or_default();
        let timeline = Timeline { name: &self.name, length, size: self.frame, scenes: &scenes, sounds: &sounds };
        let timeline_name = format!("{}.xml", short_slug(&self.name).unwrap_or_else(|| self.id.clone()));
        let place = fs::canonicalize(&self.video)?.join(&folder);
        fs::write(result.join(&timeline_name), timeline.write(&place))?;
        let guide = names.guide_text.replace("{x}", &timeline_name).replace("{name}", &self.name);
        fs::write(result.join(names.guide), guide)?;
        let place = self.video.join(&folder);
        fs::rename(&result, &place)?;
        Ok(Packaged {
            folder,
            scenes: scenes.len(),
            audio,
            captions: captions.len(),
            megabytes: (folder_bytes(&place)? as f64 / 1e5).round_ties_even() / 10.0,
        })
    }

    /// Draws the page without captions. The recorder starts a new group of pictures at every cut, so
    /// scenes can be cut apart without encoding them again.
    fn record(&self, shop: &Path, cuts: &[u64], stop: &Stop) -> Result<()> {
        let cuts: Vec<String> = cuts.iter().map(u64::to_string).collect();
        let words =
            arguments!["layers", shop.join("web"), shop.join("frames"), self.duration.to_string(), cuts.join(",")];
        let run = Run::new(&self.recorder, words).environment(self.recorder_settings.iter().cloned());
        run.patience(Duration::from_secs(900)).wait(stop)?;
        let words = arguments!["-f", "concat", "-i", shop.join("frames/l.txt"), "-c", "copy", "-an"];
        Run::ffmpeg([words, arguments![shop.join("whole.mp4")]].concat()).wait(stop)?;
        Ok(())
    }

    /// Writes one file for every scene.
    fn cut(&self, shop: &Path, result: &Path, cuts: &[u64], stop: &Stop) -> Result<Vec<(Part, u64, u64)>> {
        let names = self.language.names();
        let at: Vec<String> = cuts.iter().map(u64::to_string).collect();
        let mut words = arguments!["-i", shop.join("whole.mp4"), "-c", "copy", "-an", "-f", "segment"];
        words.extend(if cuts.is_empty() {
            arguments!["-segment_time", "99999"]
        } else {
            arguments!["-segment_frames", at.join(",")]
        });
        words.extend(arguments!["-reset_timestamps", "1", "-segment_start_number", "1", shop.join("c%03d.mp4")]);
        Run::ffmpeg(words).wait(stop)?;

        let starts = std::iter::once(0).chain(cuts.iter().copied());
        let ends = cuts.iter().copied().chain([frame(self.duration)]);
        let mut scenes = Vec::new();
        for ((start, end), i) in starts.zip(ends).zip(1..) {
            let piece = shop.join(format!("c{i:03}.mp4"));
            let (found, expected) = (count_frames(&piece, stop)?, end - start);
            if found != expected {
                return Err(Error::WrongLength { scene: i, found, expected });
            }
            // the last one of two scenes that start in the same frame
            let scene = self.scenes.iter().rfind(|scene| frame(scene.start) == start);
            let name = scene.map_or_else(|| format!("{} {i}", names.scene), |scene| scene.name.clone());
            let file = format!("{}/{i:02}-{}.mp4", names.scenes, short_slug(&name).unwrap_or("canh".into()));
            let words = arguments!["-i", piece, "-c", "copy", "-movflags", "+faststart", result.join(&file)];
            Run::ffmpeg(words).wait(stop)?;
            scenes.push((Part { name, file }, start, end));
        }
        Ok(scenes)
    }
}

fn count_frames(file: &Path, stop: &Stop) -> Result<u64> {
    let mut words = arguments!["-v", "error", "-select_streams", "v", "-count_packets"];
    words.extend(arguments!["-show_entries", "stream=nb_read_packets", "-of", "csv=p=0", file]);
    let printed = Run::new("ffprobe", words).wait(stop)?.output;
    Ok(String::from_utf8_lossy(&printed).trim().trim_matches(',').parse().unwrap_or(0))
}

fn short_slug(name: &str) -> Option<String> {
    let short: String = slug(name).chars().take(40).collect();
    Some(short.trim_matches('-').to_owned()).filter(|short| !short.is_empty())
}

/// Captions as an `.srt` file.
fn subtitles(captions: &[Caption]) -> String {
    let time = |seconds: f64| {
        let all = (seconds * 1000.0).round_ties_even().max(0.0) as u64;
        let (hours, minutes) = (all / 3_600_000, all / 60_000 % 60);
        format!("{hours:02}:{minutes:02}:{:02},{:03}", all / 1000 % 60, all % 1000)
    };
    let one = |(caption, i): (&Caption, usize)| {
        format!("{i}\n{} --> {}\n{}\n", time(caption.start), time(caption.end), caption.text)
    };
    captions.iter().zip(1..).map(one).collect::<Vec<_>>().join("\n")
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if fs::metadata(entry.path())?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn folder_bytes(folder: &Path) -> io::Result<u64> {
    let mut all = 0;
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        all += if entry.file_type()?.is_dir() { folder_bytes(&entry.path())? } else { entry.metadata()?.len() };
    }
    Ok(all)
}

#[cfg(test)]
mod tests;
