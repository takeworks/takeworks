//! A desk in a folder of its own, for tests. Its agent and its camera are small scripts.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};
use takeworks_agent::Agents;
use takeworks_library::Library;
use takeworks_narration::{ElevenLabs, Narrator, Packs, Voice};
use takeworks_settings::SettingsFile;
use takeworks_sources::{Imagery, Web, YtDlp};
use takeworks_speech::Recognizer;
use takeworks_video::Videos;

use crate::{Camera, Crew, Desk, Events, Host, Places, Productions, Tool};

/// Stands in for the app.
#[derive(Debug, Default)]
pub struct TestHost {
    /// What tools were asked for.
    pub no_account: bool,
    pub calls: Mutex<Vec<(String, Value)>>,
}

impl Host for TestHost {
    fn tools<'a>(&'a self, _: Option<&'a str>) -> BoxFuture<'a, Vec<Tool>> {
        Box::pin(async { Vec::new() })
    }

    fn call<'a>(&'a self, _: Option<&'a str>, tool: &'a Tool, input: Value) -> BoxFuture<'a, Result<String, String>> {
        self.calls.lock().unwrap().push((tool.name.clone(), input));
        Box::pin(async { Ok("done".to_owned()) })
    }

    fn voices(&self, is_english: bool) -> BoxFuture<'_, Result<Vec<Voice>, String>> {
        if self.no_account {
            return Box::pin(async { Err("Add an ElevenLabs key first".into()) });
        }
        let voice = |id: &str, name: &str| Voice {
            id: id.into(),
            name: name.into(),
            about: String::new(),
            preview: String::new(),
            other: false,
            machine: false,
        };
        let mut voices = vec![voice("paid", "Anna")];
        if is_english {
            voices.push(voice("kokoro:af_heart", "Heart"));
        }
        Box::pin(async { Ok(voices) })
    }

    fn usual_voice(&self) -> BoxFuture<'_, String> {
        Box::pin(async { "kokoro:af_heart".to_owned() })
    }

    fn voice_key(&self) -> Option<String> {
        None
    }

    fn memory_fill(&self, _: &Path) -> Option<(String, f64)> {
        None
    }

    fn trash(&self, folder: &Path) -> bool {
        fs::remove_dir_all(folder).is_ok()
    }
}

/// Writes a small shell script that can be started. Windows cannot start it, so tests that need one run elsewhere.
pub fn program(path: &Path, script: &str) {
    fs::write(path, format!("#!/bin/sh\n{script}\n")).unwrap();
    #[cfg(unix)]
    fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

/// Puts the fonts for words on the picture into a home.
pub(crate) fn add_fonts(home: &Path) {
    let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/page");
    for font in takeworks_timeline::Font::ALL {
        fs::copy(page.join(font.file()), home.join("assets/page").join(font.file())).unwrap();
    }
}

/// A desk in `home`. Its agent is `bin/codex`, its camera `tools/mac/recorder`; the test writes both.
pub fn desk(home: &Path) -> Desk {
    let at = |name: &str| home.join(name);
    for folder in ["bin", "tools/mac", "skills", "library", "videos", "assets/fonts", "assets/page"] {
        fs::create_dir_all(at(folder)).unwrap();
    }
    program(&at("helper"), "exit 1");
    fs::write(at("settings.json"), json!({"agent": "codex"}).to_string()).unwrap();
    let search_path = format!("{}/bin:/bin:/usr/bin", home.display());
    let agents = Agents::new(search_path.clone(), at("models.json"), reqwest::Client::new());
    let videos = Videos::new(at("videos"));
    // the sounds that ship with the app
    std::fs::write(at("assets/fonts/BeVietnamPro-Medium.ttf"), "").unwrap();
    let kits = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/kits");
    let recognizer = Recognizer::new([at("voices")]);
    let narrator = Narrator {
        recognizer: recognizer.clone(),
        packs: Arc::new(Packs::new(at("voices"), None)),
        program: at("takeworks-voice"),
        eleven: ElevenLabs::new(Some("http://127.0.0.1:9".into())).unwrap(),
    };
    Desk {
        library: Arc::new(Library::new(at("skills"), at("library"))),
        productions: Arc::new(Productions::open(videos.clone(), Events::default())),
        videos,
        crew: Arc::new(Crew {
            settings: Arc::new(SettingsFile::new(at("settings.json"))),
            agents: Arc::new(agents),
            search_path,
            helper: at("helper"),
        }),
        reader: Arc::new(YtDlp::new(at("programs"))),
        recognizer,
        narrator,
        camera: Camera { tools: at("tools"), sources: at("assets") },
        web: Web::default(),
        imagery: Arc::new(Imagery::new(at("library/satellite"), kits.join("globe"))),
        places: Places { assets: at("assets"), kits },
        host: Arc::new(TestHost::default()),
        recording: Arc::default(),
    }
}
