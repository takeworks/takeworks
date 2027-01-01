//! Remembers what each agent offers, so opening a menu does not start a program every time.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::PoisonError,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::Value;
use takeworks_settings::{AgentId, Effort, write_private};
use tokio::sync::Mutex;

use crate::{
    models::{self, Model},
    process::Programs,
};

const FRESH_FOR: Duration = Duration::from_secs(600);
const OPENROUTER_MODELS: &str = "https://openrouter.ai/api/v1/models";

/// Whether an agent can work.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Status {
    /// Its program is on this machine.
    pub installed: bool,
    /// The user is signed in.
    pub signed_in: bool,
    /// Command that gets the user one step further. Empty when there is none.
    pub fix: &'static str,
    /// Nobody asked this agent yet, so `signed_in` is only a guess.
    pub unchecked: bool,
}

type Slot = Mutex<Option<(Instant, Vec<Model>)>>;

/// The agents on this machine.
#[derive(Debug)]
pub struct Agents {
    programs: Programs,
    web: reqwest::Client,
    last_known: PathBuf,
    writing: Mutex<()>,
    /// Who was signed in when last asked, also before the app was closed.
    signed_in: std::sync::Mutex<HashMap<AgentId, bool>>,
    slots: HashMap<AgentId, Slot>,
}

impl Agents {
    /// `search_path` is where programs are looked for. `last_known` keeps the lists for when an agent does not answer.
    pub fn new(search_path: String, last_known: impl Into<PathBuf>, web: reqwest::Client) -> Self {
        let last_known = last_known.into();
        let signed_in: HashMap<AgentId, bool> = fs::read(signed_in_file(&last_known))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            programs: Programs { search_path },
            web,
            last_known,
            writing: Mutex::default(),
            signed_in: signed_in.into(),
            slots: AgentId::ALL.into_iter().map(|a| (a, Slot::default())).collect(),
        }
    }

    /// Models the agent offers. When it does not answer: the last list, or only the usual model.
    pub async fn models(&self, agent: AgentId) -> Vec<Model> {
        if let Some(models) = self.answered(agent).await {
            return models;
        }
        self.known_models(agent)
    }

    /// The last list, or only the usual model. Asks nobody.
    fn known_models(&self, agent: AgentId) -> Vec<Model> {
        let known = self.last_models(agent);
        if !known.is_empty() {
            return known;
        }
        let id = models::usual(agent).to_owned();
        vec![Model {
            name: id.clone(),
            id,
            effort: if matches!(agent, AgentId::Cursor | AgentId::Grok | AgentId::Byok) {
                vec![]
            } else {
                Effort::ALL[..4].to_vec()
            },
            ..Default::default()
        }]
    }

    /// The list the agent gave last, also before the app was closed. Empty when it never did. Asks nobody.
    pub fn last_models(&self, agent: AgentId) -> Vec<Model> {
        self.read_last_known::<HashMap<AgentId, Vec<Model>>>().remove(&agent).unwrap_or_default()
    }

    /// Model used until the user picks one: the usual one, or what the agent recommends once that is gone.
    pub async fn default_model(&self, agent: AgentId) -> String {
        best_model(agent, &self.models(agent).await)
    }

    /// The same from the last list, right away.
    pub fn known_default_model(&self, agent: AgentId) -> String {
        best_model(agent, &self.known_models(agent))
    }

    /// Whether the agent is installed, and whether it was signed in when last asked. Starts no program.
    pub fn known_status(&self, agent: AgentId, has_key: bool) -> Status {
        let installed = agent.is_api() || self.programs.has(agent.program());
        let known = match agent {
            AgentId::Api | AgentId::Byok => Some(has_key),
            _ => self.signed_in.lock().unwrap_or_else(PoisonError::into_inner).get(&agent).copied(),
        };
        Status {
            installed,
            signed_in: installed && known.unwrap_or(true),
            fix: fix(agent, installed),
            unchecked: installed && known.is_none(),
        }
    }

    /// Asks the agent whether it is signed in and what it offers. `known_status` and `known_default_model` tell the
    /// answers from then on, also after a restart.
    pub async fn check(&self, agent: AgentId, has_key: bool) {
        match agent {
            AgentId::Api | AgentId::Byok if !has_key => {} // the list is large, and of no use without a key
            // its list is also the answer to whether it is signed in
            AgentId::Agy | AgentId::Grok => {
                self.status(agent, has_key).await;
            }
            _ => {
                tokio::join!(self.status(agent, has_key), self.answered(agent));
            }
        }
    }

    /// Whether the agent is installed and signed in. `has_key` says whether an API key is saved.
    pub async fn status(&self, agent: AgentId, has_key: bool) -> Status {
        let installed = agent.is_api() || self.programs.has(agent.program());
        let signed_in = installed
            && match agent {
                AgentId::Codex => self.programs.succeeds("codex", &["login", "status"]).await,
                AgentId::Claude => self.programs.succeeds("claude", &["auth", "status"]).await,
                AgentId::Agy => self.answered(agent).await.is_some(), // it has no command for this, but only answers after login
                AgentId::Grok => self.answered(agent).await.is_some(),
                AgentId::Cursor => self.programs.succeeds(agent.program(), &["status"]).await,
                AgentId::Api | AgentId::Byok => has_key,
            };
        if installed && !agent.is_api() {
            self.remember_sign_in(agent, signed_in).await;
        }
        Status { installed, signed_in, fix: fix(agent, installed), unchecked: false }
    }

    /// Whether a program the app needs is on this machine.
    pub fn has_program(&self, name: &str) -> bool {
        self.programs.has(name)
    }

    /// The agent's own answer, at most ten minutes old. Two callers never ask the same agent at once.
    async fn answered(&self, agent: AgentId) -> Option<Vec<Model>> {
        let mut slot = self.slots[&agent].lock().await;
        if let Some((at, models)) = &*slot
            && at.elapsed() < FRESH_FOR
        {
            return Some(models.clone());
        }
        let models = self.ask(agent).await.filter(|m| !m.is_empty())?;
        *slot = Some((Instant::now(), models.clone()));
        self.remember(agent, &models).await;
        Some(models)
    }

    async fn ask(&self, agent: AgentId) -> Option<Vec<Model>> {
        match agent {
            AgentId::Codex => {
                self.programs.ask("codex", &["app-server"], &models::codex_questions(), models::from_codex).await
            }
            AgentId::Claude => {
                let args = "-p --input-format stream-json --output-format stream-json --verbose --strict-mcp-config --no-session-persistence --setting-sources";
                let args: Vec<&str> = args.split(' ').chain([""]).collect();
                self.programs.ask("claude", &args, &[models::claude_question()], models::from_claude).await
            }
            AgentId::Agy => Some(models::from_agy(&self.programs.output("agy", &["models"]).await)),
            AgentId::Grok => {
                let output = self.programs.output("grok", &["models"]).await;
                let (_, list) = output.split_once("Available models:")?;
                Some(
                    list.lines()
                        .filter_map(|line| {
                            let mut parts = line.split_whitespace();
                            let marker = parts.next()?;
                            if !matches!(marker, "-" | "*") {
                                return None;
                            }
                            let id = parts.next()?.to_owned();
                            Some(Model { name: id.clone(), id, recommended: marker == "*", ..Model::default() })
                        })
                        .collect(),
                )
            }
            AgentId::Cursor | AgentId::Byok => None,
            AgentId::Api => {
                let answer = self.web.get(OPENROUTER_MODELS).timeout(Duration::from_secs(20)).send().await.ok()?;
                let body = answer.error_for_status().ok()?.bytes().await.ok()?;
                Some(models::from_openrouter(&serde_json::from_slice(&body).ok()?))
            }
        }
    }

    fn read_last_known<T: serde::de::DeserializeOwned + Default>(&self) -> T {
        fs::read(&self.last_known).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    async fn remember_sign_in(&self, agent: AgentId, signed_in: bool) {
        let _turn = self.writing.lock().await;
        let known = {
            let mut known = self.signed_in.lock().unwrap_or_else(PoisonError::into_inner);
            if known.insert(agent, signed_in) == Some(signed_in) {
                return;
            }
            serde_json::to_vec(&*known).unwrap_or_default()
        };
        // only a convenience for the next start, like the lists
        let _ = write_private(&signed_in_file(&self.last_known), &known);
    }

    async fn remember(&self, agent: AgentId, models: &[Model]) {
        let _turn = self.writing.lock().await;
        let mut known: serde_json::Map<String, Value> = self.read_last_known();
        known.insert(agent.id().into(), serde_json::to_value(models).unwrap_or_default());
        // only a convenience for the next start, so a failed write is not worth an error
        let _ = write_private(&self.last_known, Value::from(known).to_string().as_bytes());
    }
}

/// Next to the lists of models.
fn signed_in_file(last_known: &Path) -> PathBuf {
    last_known.with_file_name("signed-in.json")
}

/// The usual model, or what the agent recommends once that is gone.
fn best_model(agent: AgentId, offered: &[Model]) -> String {
    let usual = models::usual(agent);
    let still_there = offered.iter().any(|m| m.id == usual || m.real_name == usual);
    let best = offered.iter().find(|m| m.recommended).or(offered.first());
    if still_there { usual.to_owned() } else { best.map_or(usual.to_owned(), |m| m.id.clone()) }
}

/// Command that gets the user one step further with an agent.
fn fix(agent: AgentId, installed: bool) -> &'static str {
    match (agent, installed) {
        (AgentId::Codex, true) => "codex login",
        (AgentId::Codex, false) if cfg!(windows) => "irm https://chatgpt.com/codex/install.ps1 | iex",
        (AgentId::Codex, false) => "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
        (AgentId::Claude, true) => "claude auth login",
        (AgentId::Claude, false) if cfg!(windows) => "irm https://claude.ai/install.ps1 | iex",
        (AgentId::Claude, false) => "curl -fsSL https://claude.ai/install.sh | bash",
        (AgentId::Agy, true) => "agy login",
        (AgentId::Agy, false) if cfg!(windows) => "irm https://antigravity.google/cli/install.ps1 | iex",
        (AgentId::Agy, false) => "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        (AgentId::Grok, true) => "grok login",
        (AgentId::Cursor, true) => "cursor-agent login",
        (AgentId::Cursor | AgentId::Grok | AgentId::Byok | AgentId::Api, _) => "",
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn program(folder: &std::path::Path, name: &str, script: &str) {
        let path = folder.join(name);
        fs::write(&path, format!("#!/bin/sh\necho run >> \"{}/{name}.log\"\n{script}\n", folder.display())).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn agents(home: &std::path::Path) -> Agents {
        Agents::new(format!("{}:/bin:/usr/bin", home.display()), home.join("models.json"), reqwest::Client::new())
    }

    #[tokio::test]
    async fn grok_and_cursor_are_distinct_programs() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path();
        program(dir, "grok", "printf 'Available models:\n  - slow\n  * grok-test (default)\n'");
        std::os::unix::fs::symlink(dir.join("grok"), dir.join("agent")).unwrap();
        let agents = agents(dir);
        assert_eq!(agents.default_model(AgentId::Grok).await, "grok-test");
        assert!(agents.status(AgentId::Grok, false).await.signed_in);
        assert!(!agents.status(AgentId::Cursor, false).await.installed);
        program(dir, "cursor-agent", r#"[ "$1" = status ]"#);
        assert!(agents.status(AgentId::Cursor, false).await.signed_in);
        assert!(!agents.known_status(AgentId::Byok, false).signed_in);
    }

    #[tokio::test]
    async fn lists_are_kept_and_survive_a_silent_agent() {
        let home = tempfile::tempdir().unwrap();
        program(home.path(), "agy", "printf 'new-model-low\\tNew Model (Low)\\n'");
        let first = agents(home.path());
        assert_eq!(first.models(AgentId::Agy).await[0].name, "New Model");
        assert_eq!(first.default_model(AgentId::Agy).await, "new-model");
        assert!(first.status(AgentId::Agy, false).await.signed_in);
        assert_eq!(fs::read_to_string(home.path().join("agy.log")).unwrap().lines().count(), 1);

        program(home.path(), "agy", "exit 1");
        let later = agents(home.path());
        assert_eq!(later.models(AgentId::Agy).await[0].id, "new-model");
        assert!(!later.status(AgentId::Agy, false).await.signed_in);
    }

    #[tokio::test]
    async fn a_missing_agent_still_has_its_usual_model() {
        let home = tempfile::tempdir().unwrap();
        let agents = agents(home.path());
        assert_eq!(agents.models(AgentId::Codex).await[0].id, "gpt-6.3-astra");
        assert_eq!(
            agents.status(AgentId::Codex, false).await,
            Status {
                installed: false,
                signed_in: false,
                fix: "curl -fsSL https://chatgpt.com/codex/install.sh | sh",
                unchecked: false
            }
        );
        assert!(agents.status(AgentId::Api, true).await.signed_in);
    }

    #[tokio::test]
    async fn the_last_answers_are_told_without_asking() {
        let home = tempfile::tempdir().unwrap();
        program(home.path(), "agy", "printf 'new-model-low\\tNew Model (Low)\\n'");
        let first = agents(home.path());
        let guess = first.known_status(AgentId::Agy, false);
        assert!(guess.installed && guess.signed_in && guess.unchecked);
        assert!(!first.known_status(AgentId::Claude, false).installed);
        assert!(!home.path().join("agy.log").exists());

        assert!(first.last_models(AgentId::Agy).is_empty());
        first.check(AgentId::Agy, false).await;
        first.check(AgentId::Api, false).await;
        assert_eq!(fs::read_to_string(home.path().join("agy.log")).unwrap().lines().count(), 1);

        // after a restart
        program(home.path(), "agy", "exit 1");
        let later = agents(home.path());
        let known = later.known_status(AgentId::Agy, false);
        assert!(known.signed_in && !known.unchecked);
        assert_eq!(later.known_default_model(AgentId::Agy), "new-model");
        assert_eq!(later.last_models(AgentId::Agy)[0].name, "New Model");
        later.check(AgentId::Agy, false).await;
        assert!(!later.known_status(AgentId::Agy, false).signed_in);
        assert!(!agents(home.path()).known_status(AgentId::Agy, false).signed_in);
    }

    #[tokio::test]
    async fn codex_is_asked_line_by_line() {
        let home = tempfile::tempdir().unwrap();
        program(
            home.path(),
            "codex",
            "read a; read b; read c; echo not json; echo '{\"id\":2,\"result\":{\"data\":[{\"model\":\"m\"}]}}'; sleep 30",
        );
        let started = Instant::now();
        assert_eq!(agents(home.path()).models(AgentId::Codex).await[0].id, "m");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
