//! The voices the user can pick, the key for ElevenLabs, and what is installed on this computer.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_narration::{Error, Installer, Item, LocalVoice, Narrator, Packs, Voice, free_voices};
use takeworks_pipeline::Camera;
use takeworks_settings::{SettingsFile, write_private};

use crate::{
    commands::{Refusal, Reply, bad_request, refuse},
    system::free_bytes,
};

/// The name of the voice key, in its file and in the environment.
const KEY: &str = "ELEVENLABS_API_KEY";
/// Reads English when the user picked nobody: George, a voice every account of ElevenLabs has, or a free one.
const USUAL: (&str, &str) = ("JBFqnCBsd6RMkjVDRZzb", "kokoro:af_heart");

/// Everything about voices.
#[derive(Debug, Clone)]
pub struct Voices {
    narrator: Narrator,
    installer: Installer,
    camera: Camera,
    settings: Arc<SettingsFile>,
    /// The file with the key. Only the user can read it.
    key_file: PathBuf,
}

impl From<Error> for Refusal {
    fn from(e: Error) -> Self {
        refuse(e.to_string())
    }
}

impl Voices {
    pub fn new(narrator: Narrator, camera: Camera, settings: Arc<SettingsFile>, key_file: PathBuf) -> Self {
        Self { installer: Installer::new(narrator.clone()), narrator, camera, settings, key_file }
    }

    /// The key for ElevenLabs.
    pub fn key(&self) -> Option<String> {
        let saved = std::fs::read(&self.key_file).ok();
        let saved: Option<Value> = saved.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let saved = saved.and_then(|keys| keys[KEY].as_str().map(str::to_owned));
        saved.or_else(|| std::env::var(KEY).ok()).filter(|key| !key.is_empty())
    }

    /// Keeps a key that works.
    pub async fn save_key(&self, key: &str) -> Result<(), Refusal> {
        let key = key.trim();
        self.narrator.eleven.check(key).await?;
        write_private(&self.key_file, json!({KEY: key}).to_string().as_bytes()).map_err(|e| {
            takeworks_video::diagnostic!("the voice key was not saved: {e}");
            refuse("Could not save the key")
        })
    }

    /// Who reads a new English video.
    pub fn usual(&self) -> String {
        let chosen = self.settings.read().map(|settings| settings.english_voice).unwrap_or_default();
        usual(chosen, self.key().is_some())
    }

    /// The voices of the user's account. For English also the free ones of this computer.
    pub async fn list(&self, is_english: bool) -> Result<Vec<Voice>, Refusal> {
        let mut voices = if is_english { free_voices() } else { Vec::new() };
        match self.key() {
            Some(key) => voices.extend(self.narrator.eleven.voices(&key).await?),
            None if is_english => return Ok(voices),
            None => return Err(refuse("Add an ElevenLabs key first")),
        }
        let chosen = self.settings.read().map(|settings| settings.english_voice).unwrap_or_default();
        voices.sort_by_cached_key(|v| (!v.machine, v.id != chosen, v.other, v.name.to_lowercase()));
        Ok(voices)
    }

    /// Keep local voices available when the account is absent or offline.
    pub async fn narrators(&self, english: bool) -> Value {
        let installed = self.narrator.packs.has(if english { Item::English } else { Item::Vietnamese });
        let mut voices = if english {
            json!(free_voices())
        } else {
            json!([{"id":"free","machine":true,"name":LocalVoice::narrator().name}])
        };
        let has_key = self.key().is_some();
        let mut result = json!({"installed":installed});
        if let Some(key) = self.key() {
            match self.narrator.eleven.voices(&key).await {
                Ok(paid) => {
                    if let Some(local) = voices.as_array_mut() {
                        local.extend(paid.into_iter().map(|v| json!(v)));
                    }
                }
                Err(_) => result["account_unavailable"] = json!(true),
            }
        }
        let local = if english { "kokoro" } else { "vieneu" };
        let eleven = if has_key {
            json!({"name": "elevenlabs", "ready": true, "paid": true})
        } else {
            json!({"name": "elevenlabs", "ready": false, "paid": true,
                "why": "No API key. The user can add one in Settings."})
        };
        result["engines"] = json!([
            {"name": local, "ready": installed, "paid": false},
            eleven,
        ]);
        result["voices"] = voices;
        result
    }

    /// Voices the user can pick, as id and name.
    pub async fn names(&self) -> Result<BTreeMap<String, String>, Refusal> {
        Ok(self.list(true).await?.into_iter().map(|voice| (voice.id, voice.name)).collect())
    }

    /// How far each install is.
    pub fn progress(&self) -> Value {
        json!(self.installer.progress())
    }

    /// `{"item": "english"}` installs, with `"stop": true` it stops.
    pub fn install(&self, input: Value) -> Reply {
        #[derive(Deserialize)]
        struct Input {
            item: Item,
            #[serde(default)]
            stop: bool,
        }
        let Input { item, stop } = serde_json::from_value(input).map_err(|_| bad_request())?;
        if stop {
            self.installer.stop(item);
        } else {
            self.installer.start(item, free_space(self.narrator.packs.folder()))?;
        }
        Ok(self.progress())
    }

    /// Stops the installs, when the app closes.
    pub fn close(&self) {
        self.installer.close();
    }

    /// What this computer has for making videos, what needs it, and how to get it. It reads the disk.
    pub fn checks(&self) -> Value {
        let packs = &self.narrator.packs;
        let how = |mac: &'static str| if cfg!(windows) { "winget install Gyan.FFmpeg" } else { mac };
        let pack =
            |item| (!packs.has(item)).then(|| json!({"mb": megabytes(packs, item), "measure": packs.is_begun(item)}));
        let has_whisper = has_program("whisper-cli");
        let large_is_for =
            if takeworks_speech::Recognizer::HEARS_ENGLISH_LARGE { "better English" } else { "more languages" };
        let hears_large = has_whisper && packs.has(Item::TranscribeLarge);
        json!([
            {"id": "ffmpeg", "name": "Join video and audio", "needs": "video", "fix": how("brew install ffmpeg"),
                "installed": has_program("ffmpeg") && has_program("ffprobe")},
            {"id": "visuals", "name": "Render frames", "needs": "video", "fix": how("xcode-select --install"),
                "installed": self.camera.is_here() || cfg!(target_os = "macos") && has_program("swiftc")},
            // whoever has the large model already can work without the small ones
            {"id": "transcribe", "name": "Check speech and time each word", "fix": "",
                "needs": if hears_large { "better Vietnamese" } else { "video" },
                "installed": packs.has(Item::Transcribe), "install": pack(Item::Transcribe)},
            {"id": "english", "name": "English voice", "needs": "English", "fix": "",
                "installed": packs.has(Item::English), "install": pack(Item::English)},
            {"id": "vietnamese", "name": "Vietnamese voice", "needs": "Vietnamese", "fix": "",
                "installed": packs.has(Item::Vietnamese), "install": pack(Item::Vietnamese)},
            {"id": "transcribe_large", "name": "Larger speech model", "needs": large_is_for,
                "fix": if has_whisper { "" } else { how("brew install whisper-cpp") },
                "installed": hears_large, "install": pack(Item::TranscribeLarge)},
        ])
    }
}

fn usual(chosen: String, has_key: bool) -> String {
    let (paid, free) = USUAL;
    if !chosen.is_empty() && (has_key || LocalVoice::parse(&chosen).is_some()) {
        return chosen;
    }
    if has_key { paid } else { free }.to_owned()
}

fn megabytes(packs: &Packs, item: Item) -> u64 {
    packs.size(item).div_ceil(1_000_000)
}

/// Free space where a folder is or will be.
fn free_space(folder: &Path) -> Option<u64> {
    folder.ancestors().find(|folder| folder.is_dir()).and_then(free_bytes)
}

/// Whether a program is in one of the folders where commands are found.
fn has_program(name: &str) -> bool {
    let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::split_paths(&crate::search_path::folders()).any(|folder| folder.join(&name).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn narrators_say_how_to_turn_on_elevenlabs() {
        let home = tempfile::tempdir().unwrap();
        let narrator = Narrator {
            recognizer: takeworks_speech::Recognizer::new([home.path().join("voices")]),
            packs: Arc::new(Packs::new(home.path().join("voices"), None)),
            program: home.path().join("takeworks-voice"),
            eleven: takeworks_narration::ElevenLabs::new(None).unwrap(),
        };
        let camera = Camera { tools: home.path().join("tools"), sources: home.path().join("assets") };
        let settings = Arc::new(SettingsFile::new(home.path().join("settings.json")));
        let voices = Voices::new(narrator, camera, settings, home.path().join("keys.json"));
        let english = voices.narrators(true).await;
        let engines = english["engines"].as_array().unwrap();
        assert_eq!((engines[0]["name"].as_str(), engines[0]["ready"].as_bool()), (Some("kokoro"), Some(false)));
        assert_eq!((engines[1]["name"].as_str(), engines[1]["ready"].as_bool()), (Some("elevenlabs"), Some(false)));
        assert!(engines[1]["why"].as_str().is_some_and(|why| why.contains("Settings")), "{english}");
        assert!(!english.to_string().contains("ELEVENLABS_API_KEY"));
        let vietnamese = voices.narrators(false).await;
        assert_eq!(vietnamese["engines"][0]["name"], "vieneu");
        assert_eq!(vietnamese["engines"][1]["name"], "elevenlabs");
    }

    #[test]
    fn a_paid_voice_needs_a_key() {
        assert_eq!(usual(String::new(), false), "kokoro:af_heart");
        assert_eq!(usual(String::new(), true), "JBFqnCBsd6RMkjVDRZzb");
        assert_eq!(usual("paid".into(), false), "kokoro:af_heart");
        assert_eq!(usual("paid".into(), true), "paid");
        assert_eq!(usual("kokoro:bf_emma".into(), true), "kokoro:bf_emma");
    }
}
