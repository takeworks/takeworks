//! Records the narration, mixes it with music, and puts everything the page needs next to it.

use std::{fs, path::Path};

use serde_json::{Map, Value, json};
use takeworks_narration::{LocalVoice, ReadBy, Reading};
use takeworks_programs::{Run, arguments};
use takeworks_prompts::Kit;
use takeworks_sound::{Mix, build_voice, mix};
use takeworks_sources::is_older;
use takeworks_video::{MusicChoice, Sentence, Video};

use super::{Maker, rounded, write_json};
use crate::{Error, Result, outside::is_free, production::json_of, text::counted, work::busy};

/// Below this score a recording is worth another listen.
const CLEAR: f64 = 0.8;

/// Who reads.
#[derive(Debug, PartialEq)]
enum Reader {
    Nobody,
    /// The Vietnamese voice of this computer.
    Vietnamese,
    /// An English voice of this computer.
    Local(String),
    ElevenLabs(String),
}

impl Reader {
    fn of(video: &Video) -> Self {
        let is_english = video.language().is_english();
        let chosen = if is_english { &video.english_voice } else { &video.eleven_voice };
        match chosen.clone().filter(|voice| !voice.is_empty()) {
            _ if video.silent => Self::Nobody,
            Some(voice) if is_english && is_free(&voice) => Self::Local(voice),
            Some(voice) => Self::ElevenLabs(voice),
            None => Self::Vietnamese,
        }
    }

    /// The voice and what it needs. `None` when nobody reads.
    fn voice(&self, host: &dyn crate::Host) -> Result<Option<ReadBy>> {
        Ok(Some(match self {
            Self::Nobody => return Ok(None),
            Self::Vietnamese => ReadBy::Local(LocalVoice::narrator()),
            Self::Local(id) => match LocalVoice::parse(id) {
                Some(voice) => ReadBy::Local(voice),
                None => return Err(takeworks_narration::Error::BadVoice(id.clone()).into()),
            },
            Self::ElevenLabs(voice) => {
                ReadBy::ElevenLabs { voice: voice.clone(), key: host.voice_key().ok_or(Error::NoVoiceKey)? }
            }
        }))
    }

    /// The part of `video.json` about the voice.
    fn settings(&self, language: &str) -> Map<String, Value> {
        let settings = match self {
            Self::Vietnamese => json!({}),
            Self::Nobody => json!({"lang": language}),
            Self::Local(voice) => json!({"engine": "kokoro", "narrator": voice, "lang": language}),
            Self::ElevenLabs(voice) => {
                json!({"engine": "elevenlabs", "elevenlabs": {"narrator": voice}, "lang": language})
            }
        };
        settings.as_object().cloned().unwrap_or_default()
    }
}

/// Whether recording this video spends the user's credits.
pub(super) fn costs_credits(video: &Video) -> bool {
    !video.recorded && matches!(Reader::of(video), Reader::ElevenLabs(_))
}

/// ElevenLabs counts the characters that are read.
pub(super) fn credits(video: &Video) -> usize {
    video.script.iter().map(|sentence| sentence.chars().count()).sum()
}

impl Maker {
    /// Records every sentence, mixes the music and writes when each word is said. One video at a time: a voice
    /// takes most of the memory.
    pub(super) async fn record(&self) -> Result<()> {
        let _turn = self.desk.recording.lock().await;
        if self.production.read(|video| video.is_beat) {
            return self.cut_to_beat().await;
        }
        if self.production.read(|video| video.is_cut) {
            return self.cut_footage().await;
        }
        if self.production.read(|video| video.recorded) {
            return self.clean_recording().await;
        }
        self.read_aloud().await
    }

    async fn read_aloud(&self) -> Result<()> {
        if self.production.read(|video| {
            !video.silent
                && video.language().is_english()
                && video.english_voice.as_deref().unwrap_or_default().is_empty()
        }) {
            // one voice for the whole video: another choice in Settings is for later ones
            let voice = self.desk.host.usual_voice().await;
            self.production.change(|video| video.english_voice = Some(voice));
        }
        let video = self.video();
        let (reader, folder) = (Reader::of(&video), self.production.folder());
        let said = |(name, said): (&String, &Value)| Some((name.clone(), said.as_str()?.to_owned()));
        let names = video.pronunciation.iter().filter_map(said);
        let reading = reader.voice(&*self.desk.host)?.map(|voice| Reading {
            sentences: video.script.clone(),
            language: if video.language().is_english() { "en" } else { "vi" },
            pronunciation: names.collect(),
            voice,
        });
        let mut settings = reader.settings(if video.language().is_english() { "en" } else { "vi" });
        if let Some(reverb) = video.reverb {
            settings.insert("reverb".into(), json!(reverb));
        }
        if reader == Reader::Nobody
            && let Some(seconds) = video.seconds.filter(|seconds| *seconds > 0.0)
        {
            settings.insert("seconds".into(), json!(seconds));
        }
        settings.extend(self.music_settings().await?);
        let scene = |line: &String| json!({"type": "words", "soft": true, "rows": [{"text": "x"}], "lines": [line]});
        settings.extend([
            ("pack".to_owned(), json!("story")),
            ("title".to_owned(), json!(video.name)),
            ("say".to_owned(), json!(video.pronunciation)),
            ("scenes".to_owned(), video.script.iter().map(scene).collect()),
        ]);
        write_json(&folder.join("video.json"), &settings)?;

        let count = video.script.len();
        let is_silent = reader == Reader::Nobody;
        self.production.step(&match reader {
            Reader::Nobody => "Timing each line".to_owned(),
            _ if video.language().is_english() => format!("Reading {} in English", counted(count, "line")),
            _ => format!("Reading {}, a few takes each, keeping the clearest", counted(count, "line")),
        });
        let takes = reading.as_ref().map(Reading::folder);
        if let Some(reading) = reading {
            self.desk.narrator.record(&folder, reading).await?;
        }
        let build = folder.clone();
        let (duration, sentences) = busy(move |_| Ok(build_voice(&build, is_silent)?)).await?;
        let sentences = sentences.into_iter().filter_map(|voice| serde_json::from_value(json_of(voice)).ok());
        let sentences: Vec<Sentence> = sentences.collect();
        self.production.step(if is_silent { "Mixing music" } else { "Mixing music under the voice" });
        self.mix().await?;
        let unclear = takes.map(|takes| unclear_sentences(&folder, takes)).transpose()?.unwrap_or_default();
        self.production.change(|video| {
            (video.duration, video.sentences, video.recheck) = (duration, sentences, unclear);
        });
        self.prepare_page().await
    }

    /// Mixes voice, music and effects into `build/mix.wav`.
    pub(super) async fn mix(&self) -> Result<()> {
        let job = Mix { video: self.production.folder(), sounds: self.desk.places.sounds() };
        busy(move |stop| Ok(mix(&job, stop)?)).await
    }

    /// The part of `video.json` about the music. A page with paintings moves with the beat, and needs time after
    /// the last word for it.
    pub(super) async fn music_settings(&self) -> Result<Map<String, Value>> {
        let has_beat = self.look_kit().await? == Some(Kit::Paintings);
        let (undecided, wanted) = self.production.read(|video| (video.music.is_none(), video.project_music.clone()));
        if has_beat && undecided {
            let track = self.with_library(move |library| {
                let wanted = library.track(wanted.as_deref().unwrap_or_default())?;
                Ok(wanted.map_or_else(|| library.next_track(), |track| Ok(Some(track)))?)
            });
            if let Some(track) = track.await? {
                let music = MusicChoice { code: Some(track.code), ..MusicChoice::default() };
                self.production.change(|video| video.music = Some(music));
            }
        }
        let (music, score) =
            self.production.read(|video| (video.music.clone().unwrap_or_default(), video.score.clone()));
        let mut drop = None;
        let code = music.code.filter(|code| !code.is_empty());
        let has_song = code.is_some();
        if let Some(code) = code {
            let folder = self.production.folder();
            let at = music.drop_at.filter(|at| *at != 0.0);
            drop = self.with_library(move |library| Ok(library.use_track(&code, at, &folder)?)).await?;
        }
        let has_song = has_song && drop.is_some_and(|drop| drop != 0.0);
        let mut settings = Map::new();
        if let Some(score) = score.filter(|_| !has_beat && !has_song) {
            settings.insert("score".into(), json_of(score));
        }
        if has_beat {
            let drop = drop.filter(|drop| *drop != 0.0).unwrap_or(0.6);
            settings.insert("music_style".into(), json!("beat"));
            settings.insert("tail".into(), json!(rounded(3.8 + 9.0 * drop, 2)));
        }
        if has_song {
            settings.insert("track".into(), json!(true));
        }
        Ok(settings)
    }

    pub(super) async fn look_kit(&self) -> Result<Option<Kit>> {
        self.with_studio(|studio, video| Ok(Kit::for_look(studio, video))).await
    }

    /// Puts the words with their times, the scripts, the fonts and the kits next to the page, and the sound where
    /// the app plays it.
    pub(super) async fn prepare_page(&self) -> Result<()> {
        let web = self.production.web();
        fs::create_dir_all(&web)?;
        self.prepare_globe().await?;
        self.copy_globe(&web)?;
        self.copy_paintings(&web).await?;
        let (video, places) = (self.video(), self.desk.places.clone());
        let folder = self.production.folder();
        busy(move |stop| {
            if video.use_3d {
                let kit = places.kits.join("cutaway");
                fs::create_dir_all(web.join("kit"))?;
                let script = web.join("kit/cutaway.js");
                // a page of an older version keeps the kit it was made with
                if !is_older(&script, "Cutaway")? {
                    fs::copy(kit.join("cutaway.js"), script)?;
                    fs::copy(kit.join("guide.md"), web.join("cutaway.md"))?;
                }
            }
            if web.join("launch.md").is_file() {
                places.copy_launch_kit(&video, &web)?;
            }
            write_times(&video, &web)?;
            copy_folder(&places.assets.join("page"), &web.join("kit"), &|_| true)?;
            listenable(&folder, stop)
        })
        .await
    }

    /// The painting library, its fonts and the words one by one.
    pub(super) async fn copy_paintings(&self, web: &Path) -> Result<()> {
        if self.look_kit().await? != Some(Kit::Paintings) {
            return Ok(());
        }
        let (video, places, web) = (self.video(), self.desk.places.clone(), web.to_owned());
        let pace = self.production.folder().join("build/beats.json");
        busy(move |_| places.copy_paintings(&video, &pace, &web)).await
    }
}

/// The words and when each is said, for the agent that draws and for the check.
pub(super) fn write_times(video: &Video, web: &Path) -> Result<()> {
    let times = json!({"duration": video.duration, "aspect": video.frame().code, "sentence": video.sentences});
    write_json(&web.join("narration.json"), &times)
}

/// Turns the mix into the file the app plays. The old one stays until the new one is complete.
pub(super) fn listenable(folder: &Path, stop: &takeworks_programs::Stop) -> Result<()> {
    let fresh = folder.join("listen.part.m4a");
    Run::ffmpeg(arguments!["-i", folder.join("build/mix.wav"), "-c:a", "aac", "-b:a", "160k", &fresh]).wait(stop)?;
    Ok(fs::rename(fresh, folder.join("listen.m4a"))?)
}

pub(super) fn read_json<T: serde::de::DeserializeOwned>(file: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&fs::read(file)?).map_err(std::io::Error::other)?)
}

/// Copies files whose name fits, over those that are there. Links are followed.
pub(super) fn copy_folder(from: &Path, to: &Path, fits: &dyn Fn(&str) -> bool) -> Result<()> {
    fs::create_dir_all(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let name = item.file_name();
        if !fits(&name.to_string_lossy()) {
            continue;
        }
        if item.path().is_dir() {
            copy_folder(&item.path(), &to.join(name), fits)?;
        } else {
            fs::copy(item.path(), to.join(name))?;
        }
    }
    Ok(())
}

/// Sentences the recognizer did not hear well.
fn unclear_sentences(folder: &Path, takes: &str) -> Result<Vec<usize>> {
    let takes: Map<String, Value> = read_json(&folder.join(takes).join("takes.json"))?;
    let lines: Vec<String> = read_json(&folder.join("build/lines.json"))?;
    let is_clear = |line: &String| takes.get(line).and_then(|take| take["score"].as_f64()).is_some_and(|s| s >= CLEAR);
    Ok(lines.iter().enumerate().filter(|(_, line)| !is_clear(line)).map(|(i, _)| i).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_reads_and_what_it_costs() {
        let english = |voice: &str| Video {
            language: Some("en".into()),
            english_voice: Some(voice.into()),
            script: vec!["Một.".into(), "Hai.".into()],
            ..Video::default()
        };
        let vietnamese = Video { eleven_voice: Some("abc".into()), ..Video::default() };
        assert_eq!(Reader::of(&english("kokoro:af_heart")), Reader::Local("kokoro:af_heart".into()));
        assert_eq!(Reader::of(&Video::default()), Reader::Vietnamese);
        assert!(costs_credits(&english("abc")) && costs_credits(&vietnamese));
        assert!(!costs_credits(&english("kokoro:af_heart")) && !costs_credits(&Video::default()));
        assert!(!costs_credits(&Video { silent: true, ..english("abc") }));
        assert!(!costs_credits(&Video { recorded: true, ..vietnamese }));
        assert_eq!(credits(&english("abc")), 8);
        let settings = Reader::ElevenLabs("abc".into()).settings("vi");
        assert_eq!(settings["elevenlabs"]["narrator"], "abc");
    }
}
