//! What the pipeline needs from the program around it. The desktop app answers these.

use std::{fmt::Debug, path::Path};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use takeworks_narration::Voice;

/// A tool of a server the user plugged in.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Tool {
    /// The id of its server.
    pub server: String,
    /// The name of its server.
    pub server_name: String,
    /// Its name.
    pub name: String,
    /// What it does.
    #[serde(default)]
    pub description: String,
    /// Whether the user wants to be asked first.
    #[serde(default)]
    pub ask: bool,
    /// The JSON schema of its input.
    #[serde(default)]
    pub input: Value,
}

/// The program around the pipeline.
pub trait Host: Debug + Send + Sync {
    /// The plugged-in tools a project may use.
    fn tools<'a>(&'a self, project: Option<&'a str>) -> BoxFuture<'a, Vec<Tool>>;

    /// Calls one of them. An error is written for the user.
    fn call<'a>(
        &'a self,
        project: Option<&'a str>,
        tool: &'a Tool,
        input: Value,
    ) -> BoxFuture<'a, Result<String, String>>;

    /// The voices of the user's account. For English also the free ones of this computer.
    fn voices(&self, is_english: bool) -> BoxFuture<'_, Result<Vec<Voice>, String>>;

    /// The voice of a new English video.
    fn usual_voice(&self) -> BoxFuture<'_, String>;

    /// The key for ElevenLabs. Only the program that records gets it.
    fn voice_key(&self) -> Option<String>;

    /// The agent of the video in this folder, and how full its memory is, from 0 to 1.
    fn memory_fill(&self, folder: &Path) -> Option<(String, f64)>;

    /// Moves a folder to the Trash. False: it is still there.
    fn trash(&self, folder: &Path) -> bool;

    /// Free space on the disk that holds a folder. `None`: not known.
    fn free_bytes(&self, _folder: &Path) -> Option<u64> {
        None
    }
}

/// Whether a voice costs nothing.
pub(crate) fn is_free(voice: &str) -> bool {
    takeworks_narration::LocalVoice::parse(voice).is_some()
}
