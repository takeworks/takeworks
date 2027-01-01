//! The choices the user makes once: agent, models, spending limit and language.
//!
//! They live in one small JSON file that only the user can read, outside the project folder so
//! it never ends up in git.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Result of a settings call.
pub type Result<T> = std::result::Result<T, Error>;

/// Why a setting was refused. The messages are written for the person using the app.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("Model names can only use letters, numbers and . - _ : /")]
    BadModelName,
    #[error("The limit must be between $0.10 and $100")]
    BadSpendingCap,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("The settings file is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}

/// A program or service that does the thinking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentId {
    /// OpenAI Codex.
    Codex,
    /// Claude Code.
    Claude,
    /// Google Antigravity.
    Agy,
    /// Grok Build CLI.
    Grok,
    /// Cursor Agent CLI.
    Cursor,
    /// A user-defined OpenAI-compatible endpoint.
    Byok,
    /// The user's own OpenRouter key.
    Api,
}

impl AgentId {
    /// Every agent, in the order the UI shows them.
    pub const ALL: [Self; 7] = [Self::Codex, Self::Claude, Self::Agy, Self::Grok, Self::Cursor, Self::Api, Self::Byok];

    /// The agent with this id.
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.id() == id)
    }

    /// Short name used in files and addresses.
    pub fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::Agy => "agy",
            Self::Grok => "grok",
            Self::Cursor => "cursor",
            Self::Byok => "byok",
            Self::Api => "api",
        }
    }

    /// Command to launch, distinct from the Cursor desktop editor.
    pub fn program(self) -> &'static str {
        if self == Self::Cursor { "cursor-agent" } else { self.id() }
    }

    /// Whether the app runs its own HTTP agent.
    pub fn is_api(self) -> bool {
        matches!(self, Self::Api | Self::Byok)
    }

    /// Name shown to the user.
    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Claude => "Claude Code",
            Self::Agy => "Antigravity",
            Self::Grok => "Grok Build",
            Self::Cursor => "Cursor",
            Self::Byok => "OpenAI-compatible",
            Self::Api => "API key",
        }
    }
}

/// How long a model thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs, reason = "the names say it")]
pub enum Effort {
    Low,
    Medium,
    High,
    #[serde(rename = "xhigh")]
    ExtraHigh,
    Max,
}

impl Effort {
    /// Every level, lowest first.
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::ExtraHigh, Self::Max];

    /// The level with this id.
    pub fn parse(id: &str) -> Option<Self> {
        serde_json::from_value(Value::from(id)).ok()
    }
}

/// Language of the interface.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs, reason = "the names say it")]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "vi")]
    Vietnamese,
}

/// Model and effort for one agent. Empty means the app chooses.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelChoice {
    /// Model id.
    pub model: String,
    /// How long it thinks.
    #[serde(with = "empty_is_none")]
    pub effort: Option<Effort>,
}

/// Everything in the settings file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Who does the work. `None` until the user picks one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentId>,
    /// Model chosen for each agent.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub models: BTreeMap<AgentId, ModelChoice>,
    /// Most US dollars one video may spend with an API key.
    #[serde(rename = "cap", skip_serializing_if = "Option::is_none")]
    pub spending_cap: Option<f64>,
    /// Language of the interface.
    #[serde(rename = "lang")]
    pub language: Language,
    /// Voice for English videos. Empty until the user picks one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub english_voice: String,
    /// Whether the welcome screen is done.
    pub welcomed: bool,
    /// Whether new versions are looked for and downloaded by themselves. On until the user turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_update: Option<bool>,
    /// Whether the icon sits in the macOS menu bar. On until the user turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_bar: Option<bool>,
    /// Whether the app may report that it was opened, without saying who or what. On until the user turns it off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count_use: Option<bool>,
    /// Fields written by a newer version. They are kept as they are.
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Settings {
    /// Whether the app may look for updates by itself.
    pub fn updates_itself(&self) -> bool {
        self.auto_update.unwrap_or(true)
    }

    /// Whether the menu bar icon is shown.
    pub fn shows_in_menu_bar(&self) -> bool {
        self.menu_bar.unwrap_or(true)
    }

    /// Whether opened apps are counted.
    pub fn counts_use(&self) -> bool {
        self.count_use.unwrap_or(true)
    }

    /// Limit used until the user sets one.
    pub const DEFAULT_SPENDING_CAP: f64 = 3.0;

    /// Picks a model for one agent. A name typed by hand is accepted; the agent says so if it does not know it.
    pub fn choose_model(&mut self, agent: AgentId, model: &str, effort: Option<Effort>) -> Result<()> {
        let mut characters = model.chars();
        let valid = characters.next().is_none_or(|first| first.is_ascii_alphanumeric())
            && characters.all(|c| c.is_ascii_alphanumeric() || "_.:/[]-".contains(c))
            && model.len() != 1
            && model.len() <= 80;
        if !valid {
            return Err(Error::BadModelName);
        }
        self.models.insert(agent, ModelChoice { model: model.to_owned(), effort });
        Ok(())
    }

    /// Sets the most US dollars one video may spend.
    pub fn set_spending_cap(&mut self, dollars: f64) -> Result<()> {
        let rounded = (dollars * 100.0).round() / 100.0;
        if !(0.1..=100.0).contains(&rounded) {
            return Err(Error::BadSpendingCap);
        }
        self.spending_cap = Some(rounded);
        Ok(())
    }
}

/// Reads and changes the settings file.
#[derive(Debug)]
pub struct SettingsFile {
    path: PathBuf,
    writing: Mutex<()>,
}

impl SettingsFile {
    /// The file does not need to exist yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), writing: Mutex::new(()) }
    }

    /// The settings on disk, or the defaults when there is no file.
    pub fn read(&self) -> Result<Settings> {
        match fs::read(&self.path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Reads, changes and saves the settings in one turn. Nothing is saved when `change` fails.
    pub fn update(&self, change: impl FnOnce(&mut Settings) -> Result<()>) -> Result<Settings> {
        let _turn = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut settings = self.read()?;
        change(&mut settings)?;
        write_private(&self.path, &serde_json::to_vec_pretty(&settings)?)?;
        Ok(settings)
    }
}

/// Replaces a file in one step. Only the user can read the result.
pub fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    match fs::remove_file(&temporary) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(&temporary)?.write_all(bytes)?;
    fs::rename(temporary, path)
}

/// The UI and the video server write "no effort chosen" as an empty text.
mod empty_is_none {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Effort;

    pub fn serialize<S: Serializer>(effort: &Option<Effort>, out: S) -> Result<S::Ok, S::Error> {
        match effort {
            Some(effort) => effort.serialize(out),
            None => "".serialize(out),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Effort>, D::Error> {
        Ok(Option::<String>::deserialize(input)?.and_then(|id| Effort::parse(&id)))
    }
}
