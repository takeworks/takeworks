//! The voices of this computer. They are data (`voices.json`): a new set needs a name there and an engine that reads it.

use std::{collections::HashMap, sync::LazyLock};

use serde::{Deserialize, Serialize};

use crate::Item;

/// A voice the user can pick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Voice {
    /// `set:voice` for a voice of this computer, else the id ElevenLabs gave it.
    pub id: String,
    /// Its name.
    pub name: String,
    /// What it sounds like, in Vietnamese. The interface translates it.
    pub about: String,
    /// The address of a sample, or empty.
    pub preview: String,
    /// Whether it was made for another language than English.
    #[serde(default)]
    pub other: bool,
    /// Whether it runs on this computer and costs nothing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub machine: bool,
}

/// What reads for a set of voices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Engine {
    /// Kokoro.
    English,
    /// VieNeu.
    Vietnamese,
}

impl Engine {
    /// Its name for `takeworks-voice`.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Vietnamese => "vietnamese",
        }
    }

    /// What the user installs for it.
    pub fn item(self) -> Item {
        match self {
            Self::English => Item::English,
            Self::Vietnamese => Item::Vietnamese,
        }
    }

    /// Kokoro reads a text the same every time, so one take is enough. VieNeu reads a little differently every time.
    pub(crate) fn takes(self) -> (usize, usize) {
        match self {
            Self::English => (1, 0),
            Self::Vietnamese => (3, 4),
        }
    }

    /// How many run side by side. Kokoro is quick and only its start is slow.
    pub(crate) fn at_once(self) -> usize {
        match self {
            Self::English => 1,
            Self::Vietnamese => 3,
        }
    }
}

/// A voice of this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocalVoice {
    /// What reads.
    pub engine: Engine,
    /// Its set.
    set: String,
    /// Its name in the set.
    pub name: String,
}

#[derive(Deserialize)]
struct Set {
    engine: Engine,
}

#[derive(Deserialize)]
struct Catalog {
    sets: HashMap<String, Set>,
    voices: Vec<Voice>,
}

static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| serde_json::from_str(include_str!("voices.json")).expect("voices.json ships with the program"));

/// The voices of this computer the user can pick for English videos.
pub fn free_voices() -> Vec<Voice> {
    CATALOG.voices.iter().map(|voice| Voice { machine: true, ..voice.clone() }).collect()
}

/// What a voice sounds like in English. `about` is written in Vietnamese for the app, which translates it itself.
pub fn about_in_english(about: &str) -> String {
    let parts: Vec<String> = about
        .split(", ")
        .map(|part| match part {
            "nam" => "male".to_owned(),
            "nữ" => "female".to_owned(),
            "trung tính" => "neutral".to_owned(),
            "trẻ" => "young".to_owned(),
            "trung niên" => "middle-aged".to_owned(),
            "lớn tuổi" => "older".to_owned(),
            "giọng Mỹ" => "American".to_owned(),
            "giọng Anh" => "British".to_owned(),
            "giọng Úc" => "Australian".to_owned(),
            "giọng Ireland" => "Irish".to_owned(),
            "giọng miền Bắc" => "Northern accent".to_owned(),
            "giọng miền Nam" => "Southern accent".to_owned(),
            "giọng miền Trung" => "Central accent".to_owned(),
            other => match other.strip_prefix("giọng ") {
                Some(rest) => format!("{rest} accent"),
                None => other.to_owned(),
            },
        })
        .collect();
    parts.join(", ")
}

impl LocalVoice {
    /// The voice behind an id like `kokoro:af_heart`. `None` for a voice of ElevenLabs, whose ids have no colon.
    pub fn parse(id: &str) -> Option<Self> {
        let (set, name) = id.split_once(':')?;
        let engine = CATALOG.sets.get(set)?.engine;
        Some(Self { engine, set: set.to_owned(), name: name.to_owned() })
    }

    /// The voice that reads Vietnamese videos.
    pub fn narrator() -> Self {
        Self { engine: Engine::Vietnamese, set: "vieneu".into(), name: "Thiện Minh".into() }
    }

    /// How recordings name it. Older videos named the Vietnamese voices without their set.
    pub(crate) fn code(&self) -> String {
        match self.engine {
            Engine::Vietnamese => self.name.clone(),
            Engine::English => format!("{}:{}", self.set, self.name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voice_description_can_be_read_in_english() {
        assert_eq!(about_in_english("nữ, giọng Mỹ"), "female, American");
        assert_eq!(about_in_english("nam, trung niên, giọng Anh"), "male, middle-aged, British");
        assert_eq!(about_in_english("giọng Scotland"), "Scotland accent");
        assert_eq!(about_in_english("Warm and calm"), "Warm and calm");
        for voice in free_voices() {
            let english = about_in_english(&voice.about);
            assert!(english.is_ascii(), "{english}");
        }
    }

    #[test]
    fn every_listed_voice_can_be_read() {
        for voice in free_voices() {
            let local = LocalVoice::parse(&voice.id).unwrap();
            assert_eq!((local.engine, local.code()), (Engine::English, voice.id));
        }
        assert_eq!(LocalVoice::parse("vieneu:Thiện Minh"), Some(LocalVoice::narrator()));
        assert_eq!(LocalVoice::parse("JBFqnCBsd6RMkjVDRZzb"), None);
        assert_eq!(LocalVoice::parse("nothing:here"), None);
    }
}
