//! How far the steps of a video are.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::video::lenient;

/// A step on the way to a finished video.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepName {
    /// Hears the user's recording.
    Transcribe,
    /// Finds pages, or the part of a video to cut.
    Sources,
    /// Writes the narration, or picks sentences.
    Script,
    /// Records, or cuts and joins.
    Voice,
    /// Draws the page.
    Visuals,
    /// Photographs it and looks for mistakes.
    Check,
    /// Makes the file.
    Export,
}

impl StepName {
    /// The steps of a video that starts from an idea.
    pub const USUAL: [Self; 6] = [Self::Sources, Self::Script, Self::Voice, Self::Visuals, Self::Check, Self::Export];
    /// The steps of a video that starts from a recording.
    pub const RECORDED: [Self; 6] =
        [Self::Transcribe, Self::Script, Self::Voice, Self::Visuals, Self::Check, Self::Export];

    /// The step with this name.
    pub fn parse(name: &str) -> Option<Self> {
        [Self::Transcribe].into_iter().chain(Self::USUAL).find(|step| step.id() == name)
    }

    /// Its name in files and addresses.
    pub fn id(self) -> &'static str {
        match self {
            Self::Transcribe => "transcribe",
            Self::Sources => "sources",
            Self::Script => "script",
            Self::Voice => "voice",
            Self::Visuals => "visuals",
            Self::Check => "check",
            Self::Export => "export",
        }
    }
}

/// How far a step is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    /// Being done.
    Running,
    /// Done.
    Done,
    /// Began, and was stopped or failed.
    Stopped,
    /// Still has to start.
    #[default]
    #[serde(rename = "", other)]
    Waiting,
}

/// A line of work and when it began, in seconds since 1970.
pub type Job = (String, f64);

lenient! {
    /// One step.
    pub struct Step {
        /// How far it is.
        #[serde(rename = "st")]
        pub state: StepState,
        /// What was done so far.
        pub jobs: Vec<Job>,
        /// Seconds since 1970.
        pub started: Option<f64>,
        /// Seconds since 1970.
        pub ended: Option<f64>,
    }
}

lenient! {
    /// Work that belongs to no step.
    pub struct Work {
        /// Seconds since 1970.
        pub started: f64,
        /// Seconds since 1970.
        pub ended: Option<f64>,
        /// What was done so far.
        pub jobs: Vec<Job>,
        /// How many of them were told with a message already.
        #[serde(rename = "narration")]
        pub told: usize,
    }
}

/// Every step of a video.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Steps(pub BTreeMap<StepName, Step>);

impl<'de> Deserialize<'de> for Steps {
    fn deserialize<D: Deserializer<'de>>(input: D) -> Result<Self, D::Error> {
        let steps = BTreeMap::<String, Option<Step>>::deserialize(input)?;
        let known = steps.into_iter().filter_map(|(name, step)| Some((StepName::parse(&name)?, step?)));
        Ok(Self(known.collect()))
    }
}

impl Steps {
    /// These steps, none of them started.
    pub fn new(names: impl IntoIterator<Item = StepName>) -> Self {
        Self(names.into_iter().map(|name| (name, Step::default())).collect())
    }

    /// How far a step is.
    pub fn state(&self, name: StepName) -> StepState {
        self.0.get(&name).map_or(StepState::Waiting, |step| step.state)
    }

    /// Whether a step is done.
    pub fn is_done(&self, name: StepName) -> bool {
        self.state(name) == StepState::Done
    }

    /// Whether a step began, however it went on.
    pub fn has_begun(&self, name: StepName) -> bool {
        self.state(name) != StepState::Waiting
    }

    /// When a step began.
    pub fn started(&self, name: StepName) -> Option<f64> {
        self.0.get(&name)?.started
    }

    /// One step, to change it.
    pub fn get(&mut self, name: StepName) -> &mut Step {
        self.0.entry(name).or_default()
    }

    /// These steps have to be done again.
    pub fn reset(&mut self, names: impl IntoIterator<Item = StepName>) {
        self.0.extend(names.into_iter().map(|name| (name, Step::default())));
    }
}

/// What the user has to do before a video goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Waiting {
    /// Answer before anything starts.
    Start,
    /// Agree to pay for the voice.
    Voice,
    /// Read the narration, or answer the writer.
    #[serde(other)]
    Script,
}
