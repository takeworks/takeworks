//! Sound effects. The agent writes them as a list in the page, next to the pictures they belong to, so
//! they are kept and undone together with the page.

use std::{fs, path::Path, sync::LazyLock};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

use crate::{Result, beat::round, voice::read_json};

const GUIDE: &str = include_str!("effects_guide.md");
/// The most effects read from one page.
const MOST: usize = 200;

static BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r#"<script\b([^>]*)>(.*?)</script>"#;
    RegexBuilder::new(pattern).case_insensitive(true).dot_matches_new_line(true).build().unwrap()
});
static IS_OURS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\bid=["']sound-effects["']"#).unwrap());
static CLIP_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9-]{1,60}$").unwrap());

/// A sound that ships with the app.
#[derive(Debug, Clone, Deserialize)]
pub struct Sound {
    /// Its name in the list, and the name of its file.
    pub name: String,
    /// Its name in videos from before the names were English.
    old_name: Option<String>,
    /// What it sounds like, in Vietnamese.
    pub about: String,
    group: String,
    en: Option<English>,
    /// Goes on under a scene, and is repeated for as long as it has to.
    pub ambient: bool,
    /// Seconds.
    pub duration: Number,
    /// Seconds from its start to its loudest moment.
    pub peak_at: f64,
}

#[derive(Debug, Clone, Deserialize)]
struct English {
    about: String,
    group: String,
}

/// Every sound that ships with the app.
#[derive(Debug, Clone)]
pub struct Catalogue(Vec<Sound>);

impl Catalogue {
    /// What the interface shows of each: its name, what it sounds like in both languages, its group and its length.
    pub fn view(&self) -> Value {
        let row = |sound: &Sound| {
            let (about, group) =
                sound.en.as_ref().map_or((&sound.about, &sound.group), |english| (&english.about, &english.group));
            serde_json::json!({"name": sound.name, "about": about, "group": group, "vi": sound.about,
                "vi_group": sound.group, "duration": sound.duration, "ambient": sound.ambient})
        };
        self.0.iter().map(row).collect()
    }

    /// Every shipped sound in catalog order.
    pub fn sounds(&self) -> &[Sound] {
        &self.0
    }

    /// Reads the list in the folder with the sounds.
    pub fn read(sounds: &Path) -> Result<Self> {
        read_json(&sounds.join("catalogue.json")).map(Self)
    }

    /// The sound with this name, today's or the old one.
    pub fn get(&self, name: &str) -> Option<&Sound> {
        self.0.iter().find(|sound| sound.name == name || sound.old_name.as_deref() == Some(name))
    }

    /// Tells the agent how to use the sounds, and which there are.
    pub fn guide(&self) -> String {
        let row = |sound: &Sound| {
            let (about, group) =
                sound.en.as_ref().map_or((&sound.about, &sound.group), |english| (&english.about, &english.group));
            let bed = if sound.ambient { "yes" } else { "" };
            format!("| {} | {about} | {group} | {bed} | {} |\n", sound.name, sound.duration)
        };
        GUIDE.to_owned() + &self.0.iter().map(row).collect::<String>()
    }
}

/// One sound in a video. Seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Effect {
    /// The sound of a file the user brought, already cut.
    Clip {
        /// When it begins.
        t: f64,
        /// Name of the cut.
        clip: String,
        /// From 0.05 to 1.
        volume: f64,
        /// It takes the place of the app's music.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        music: bool,
        /// When it ends, if that is before its own end.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<f64>,
    },
    /// A sound of the app.
    Shipped {
        /// When its loudest moment is.
        t: f64,
        /// Which sound.
        name: String,
        /// From 0.05 to 1.
        volume: f64,
        /// When it ends. Only for a sound that goes on.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<f64>,
    },
}

impl Effect {
    fn start(&self) -> f64 {
        match self {
            Self::Clip { t, .. } | Self::Shipped { t, .. } => *t,
        }
    }
}

/// The effects of a page.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct PageSounds {
    /// Those that can be used, in order.
    pub sounds: Vec<Effect>,
    /// What the agent has to put right.
    pub problems: Vec<String>,
}

impl PageSounds {
    /// Reads the list in a page. `build`: the folder with the cut sounds of this video.
    pub fn read(page: &str, duration: f64, build: &Path, catalogue: &Catalogue) -> Self {
        let blocks: Vec<&str> = BLOCK
            .captures_iter(page)
            .filter(|block| IS_OURS.is_match(&block[1]))
            .map(|block| block.get(2).map_or("", |content| content.as_str()))
            .collect();
        let refused = |problem: &str| Self { sounds: Vec::new(), problems: vec![problem.to_owned()] };
        let block = match blocks[..] {
            [] => return Self::default(),
            [block] => block,
            _ => return refused("there is more than one sound-effects block, merge them into one"),
        };
        let block = if block.contains("&quot;") { html_escape::decode_html_entities(block) } else { block.into() };
        let list = match serde_json::from_str(&block) {
            Ok(Value::Array(list)) => list,
            Ok(_) => return refused("the sound-effects block must be a list"),
            Err(e) => return refused(&format!("the sound-effects block is not valid JSON: {e}")),
        };
        let mut found = Self::default();
        for (i, entry) in list.iter().take(MOST).enumerate() {
            match effect(entry, i + 1, duration, build, catalogue) {
                Ok(effect) => found.sounds.push(effect),
                Err(problem) => found.problems.push(problem),
            }
        }
        found.sounds.sort_by(|a, b| a.start().total_cmp(&b.start()));
        found.look_for_crowds(duration);
        found
    }

    fn look_for_crowds(&mut self, duration: f64) {
        let hits = self.sounds.iter().filter(|x| matches!(x, Effect::Shipped { until: None, .. })).count();
        if hits as f64 > duration * 0.9 {
            self.problems.push(format!(
                "{hits} sounds in {duration:.0} seconds are too many, remove those that go with nothing on screen"
            ));
        }
        let beds: Vec<_> = self
            .sounds
            .iter()
            .filter_map(|x| match x {
                Effect::Shipped { t, name, until: Some(until), .. } => Some((t, name, until)),
                _ => None,
            })
            .collect();
        for pair in beds.windows(2) {
            let ((_, before, until), (t, after, _)) = (pair[0], pair[1]);
            if *t < until - 1.01 {
                self.problems.push(format!(
                    "the background sounds {before} and {after} overlap at second {}",
                    python(&(*t).into())
                ));
            }
        }
    }
}

/// A value the way Python prints it. These problems were always worded with it.
fn python(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(text) if text.contains('\'') && !text.contains('"') => format!("\"{text}\""),
        Value::String(text) => format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'")),
        other => takeworks_video::json::spaced(other),
    }
}

fn effect(entry: &Value, number: usize, duration: f64, build: &Path, catalogue: &Catalogue) -> Result<Effect, String> {
    let volume = |usual: f64| round(entry["volume"].as_f64().unwrap_or(usual).clamp(0.05, 1.0), 2);
    let inside = |t: &Value| t.as_f64().filter(|t| (0.0..duration).contains(t));
    let until = |t: f64| entry["until"].as_f64().filter(|until| *until > t).map(|until| round(until.min(duration), 3));
    if let Some(clip) = entry["clip"].as_str() {
        if !CLIP_NAME.is_match(clip) || !build.join(format!("clip-{clip}.wav")).exists() {
            let clip = python(&entry["clip"]);
            return Err(format!("sound effect {number}: there is no sound of the file {clip}, call use_footage first"));
        }
        let start = entry.get("t").cloned().unwrap_or(0.into());
        let t = inside(&start)
            .ok_or_else(|| format!("the sound of {clip}: second t={} is outside the video", python(&start)))?;
        let music = entry["music"] == true;
        return Ok(Effect::Clip { t: round(t, 3), clip: clip.into(), volume: volume(0.8), music, until: until(t) });
    }
    let Some(sound) = entry["name"].as_str().and_then(|name| catalogue.get(name)) else {
        let name = python(if entry.is_object() { &entry["name"] } else { entry });
        return Err(format!("sound effect {number}: there is no sound named {name}, see effects.md"));
    };
    let (name, start) = (sound.name.clone(), &entry["t"]);
    let t = inside(start)
        .ok_or_else(|| format!("sound effect {number}, {name}: second t={} is outside the video", python(start)))?;
    let ends = entry["until"].as_f64().filter(|until| until - t >= 0.5);
    if sound.ambient && ends.is_none() {
        return Err(format!(
            "background sound {name} at second {}: until is missing, or is not after t",
            python(start)
        ));
    }
    let until = ends.filter(|_| sound.ambient).map(|until| round(until.min(duration), 3));
    Ok(Effect::Shipped { t: round(t, 3), name, volume: volume(0.5), until })
}

/// The list the mix uses.
pub(crate) fn chosen(file: &Path) -> Result<Option<Vec<Effect>>> {
    if fs::exists(file)? { read_json(file).map(Some) } else { Ok(None) }
}
