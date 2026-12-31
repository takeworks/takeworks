//! The agent the user chose, ready to be asked.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use takeworks_agent::{
    Agents, level_models,
    turn::{Answer, Event, Inbox, Price, Task, run},
};
use takeworks_settings::{AgentId, Settings, SettingsFile};
use takeworks_video::Language;

use crate::Result;

/// Who does the work: the user's choice, else what the environment says.
pub fn active_agent(settings: &Settings) -> AgentId {
    let from_env = || std::env::var("SK_AGENT").ok().and_then(|id| AgentId::parse(&id));
    settings.agent.or_else(from_env).unwrap_or(AgentId::Claude)
}

/// US dollars that one piece of work spent with an API key.
#[derive(Debug, Default)]
pub struct Spent(Mutex<f64>);

impl Spent {
    /// The sum so far.
    pub fn dollars(&self) -> f64 {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn add(&self, dollars: f64) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) += dollars;
    }
}

/// How to ask.
#[derive(Debug, Clone)]
pub struct Ask {
    /// Who is asked. `None`: the user's choice.
    pub agent: Option<AgentId>,
    /// How long it thinks, when the user did not choose. Empty: as it likes. Claude always decides by itself.
    pub effort: &'static str,
    /// A folder whose files it may read.
    pub folder: Option<PathBuf>,
    /// Whether it may change files there.
    pub may_edit: bool,
    /// The longest it may take.
    pub patience: Duration,
}

impl Default for Ask {
    fn default() -> Self {
        Self { agent: None, effort: "low", folder: None, may_edit: false, patience: Duration::from_secs(300) }
    }
}

/// Everyone who can be asked.
#[derive(Debug)]
pub struct Crew {
    /// The user's settings.
    pub settings: Arc<SettingsFile>,
    /// What each agent offers.
    pub agents: Arc<Agents>,
    /// Folders with programs, separated the way the system does it.
    pub search_path: String,
    /// The program that agents start for photos and tools.
    pub helper: PathBuf,
}

impl Crew {
    /// The language of the app's own texts.
    pub fn language(&self) -> Language {
        match self.settings.read().map(|settings| settings.language).unwrap_or_default() {
            takeworks_settings::Language::English => Language::English,
            takeworks_settings::Language::Vietnamese => Language::Vietnamese,
        }
    }

    /// Who the user chose.
    pub fn agent(&self) -> Result<AgentId> {
        Ok(active_agent(&self.settings.read()?))
    }

    /// How long the user wants this agent to think. `None`: they did not say.
    pub fn chosen_effort(&self, agent: AgentId) -> Result<Option<String>> {
        let effort = self.settings.read()?.models.get(&agent).and_then(|choice| choice.effort);
        Ok(effort.and_then(|effort| serde_json::to_value(effort).ok()?.as_str().map(str::to_owned)))
    }

    /// Asks once. The answer has the last words of the agent.
    pub async fn ask(&self, ask: &Ask, prompt: &str, spent: &Spent) -> Result<Answer> {
        let agent = ask.agent.map_or_else(|| self.agent(), Ok)?;
        let usual = if agent == AgentId::Claude { "" } else { ask.effort };
        let turn = Turn {
            effort: self.chosen_effort(agent)?.unwrap_or_else(|| usual.to_owned()),
            folder: ask.folder.clone(),
            may_edit: ask.may_edit,
            patience: ask.patience,
            is_large: ask.folder.is_some(),
            used: spent.dollars(),
            ..Turn::new(agent)
        };
        let mut count = |event: Event| {
            if let Event::Used(usage) = event {
                spent.add(usage.dollars);
            }
        };
        self.turn(turn, prompt, None, &Inbox::default(), &mut count).await
    }

    /// One turn of an agent. `tell` hears what it does.
    pub(crate) async fn turn(
        &self,
        turn: Turn,
        prompt: &str,
        session: Option<String>,
        inbox: &Inbox,
        tell: &mut (dyn FnMut(Event) + Send),
    ) -> Result<Answer> {
        let settings = self.settings.read()?;
        let agent = turn.agent;
        let mut model = turn.model.unwrap_or_default();
        if model.is_empty() {
            model = settings.models.get(&agent).map(|choice| choice.model.clone()).unwrap_or_default();
        }
        if model.is_empty() {
            model = self.agents.default_model(agent).await;
        }
        let mut price = Price::default();
        if agent == AgentId::Api {
            // a level stands for two models: one for small questions, one for large work
            if let Some([small, large]) = level_models(&model) {
                model = if turn.is_large { large } else { small }.to_owned();
            }
            let offered = self.agents.models(agent).await;
            // a negative price is one nobody knows
            let (input, output) = offered.iter().find(|m| m.id == model).and_then(|m| m.price).unwrap_or((-1.0, -1.0));
            let limit = settings.spending_cap.unwrap_or(Settings::DEFAULT_SPENDING_CAP);
            price = Price { limit, used: turn.used, input, output };
        }
        let task = Task {
            agent,
            model,
            effort: turn.effort,
            folder: turn.folder,
            may_edit: turn.may_edit,
            may_search: turn.may_search,
            search_path: self.search_path.clone(),
            environment: vec![("TAKEWORKS_HELPER".into(), self.helper.to_string_lossy().into_owned())],
            program: turn.program,
            patience: turn.patience,
            logs: turn.logs,
            spent: turn.spent,
            price,
        };
        Ok(run(&task, prompt, session, inbox, tell).await?)
    }
}

/// One turn, in every detail.
#[derive(Debug, Clone)]
pub(crate) struct Turn {
    pub(crate) agent: AgentId,
    /// `None`: the user's choice.
    pub(crate) model: Option<String>,
    /// Empty: as it likes.
    pub(crate) effort: String,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) may_edit: bool,
    pub(crate) may_search: bool,
    /// How it starts the app's program. Empty: not at all.
    pub(crate) program: String,
    pub(crate) patience: Duration,
    pub(crate) logs: Option<PathBuf>,
    /// What this conversation cost before, in US dollars.
    pub(crate) spent: f64,
    /// Worth the better model of an API key.
    pub(crate) is_large: bool,
    /// US dollars this video spent with an API key.
    pub(crate) used: f64,
}

impl Turn {
    pub(crate) fn new(agent: AgentId) -> Self {
        Self {
            agent,
            model: None,
            effort: String::new(),
            folder: None,
            may_edit: false,
            may_search: false,
            program: String::new(),
            patience: Duration::from_secs(300),
            logs: None,
            spent: 0.0,
            is_large: false,
            used: 0.0,
        }
    }
}
