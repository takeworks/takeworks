//! Turns each agent's answer into one list of models.

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use takeworks_settings::{AgentId, Effort};

/// A model the user can pick.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Model {
    /// What the agent calls it.
    pub id: String,
    /// Shown to the user.
    pub name: String,
    /// Effort levels it accepts, lowest first.
    pub effort: Vec<Effort>,
    /// Full id behind a short one such as `opus`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub real_name: String,
    /// An earlier version, shown last.
    #[serde(rename = "old", skip_serializing_if = "is_false")]
    pub earlier: bool,
    /// The agent recommends it.
    #[serde(skip_serializing_if = "is_false")]
    pub recommended: bool,
    /// One of the app's own levels, which stands for a pair of models.
    #[serde(rename = "level", skip_serializing_if = "is_false")]
    pub level: bool,
    /// US dollars per token, in and out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<(f64, f64)>,
    /// When it came out, in seconds since 1970.
    #[serde(rename = "at", skip_serializing_if = "Option::is_none")]
    pub released: Option<i64>,
}

fn is_false(value: &bool) -> bool {
    !value
}

/// The app's levels for an API key: a model for small jobs, and one that writes and draws.
const LEVELS: [(&str, [&str; 2]); 3] = [
    ("cheap", ["anthropic/claude-haiku-5.5", "google/gemini-3.8-flash"]),
    ("balanced", ["anthropic/claude-haiku-5.5", "anthropic/claude-sonnet-5.6"]),
    ("best", ["google/gemini-3.8-flash", "anthropic/claude-opus-5.6"]),
];

/// The two models behind one of the app's levels: for small questions, and for writing and drawing.
pub fn level_models(level: &str) -> Option<[&'static str; 2]> {
    LEVELS.iter().find(|(name, _)| *name == level).map(|(_, pair)| *pair)
}

/// Used until the user picks a model, as long as the agent still offers it.
pub(crate) fn usual(agent: AgentId) -> &'static str {
    match agent {
        AgentId::Codex => "gpt-6.3-astra",
        AgentId::Claude => "opus",
        AgentId::Agy => "gemini-4-neon",
        AgentId::Grok | AgentId::Cursor => "auto",
        AgentId::Byok => "BYOK",
        AgentId::Api => "balanced",
    }
}

/// `agy models` prints one line for each model and effort.
pub(crate) fn from_agy(output: &str) -> Vec<Model> {
    static LINE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?m)^([a-z0-9.\-]+?)-(low|medium|high|xhigh|max)\t(.+?) \(\w+\)\s*$").unwrap());
    let mut models: Vec<Model> = Vec::new();
    for line in LINE.captures_iter(output) {
        let Some(effort) = Effort::parse(&line[2]) else { continue };
        match models.iter_mut().find(|m| m.id == line[1]) {
            Some(model) => model.effort.push(effort),
            None => models.push(Model {
                id: line[1].into(),
                name: line[3].into(),
                effort: vec![effort],
                ..Default::default()
            }),
        }
    }
    models.iter_mut().for_each(|m| m.effort.sort());
    models
}

pub(crate) fn claude_question() -> Value {
    json!({"type": "control_request", "request_id": "m", "request": {"subtype": "initialize"}})
}

/// Claude Code lists its models while it starts up.
pub(crate) fn from_claude(answer: &Value) -> Option<Vec<Model>> {
    let models = answer["response"]["response"]["models"].as_array()?;
    let read = |m: &Value| {
        let shown = text(&m["displayName"]);
        // some versions only write "Opus" and put the version number at the start of the description
        let described = text(&m["description"]).split(" · ").next().unwrap_or_default().replace(" with 1M context", "");
        let has_version = shown.contains(|c: char| c.is_ascii_digit());
        Model {
            id: text(&m["value"]),
            name: if has_version || described.is_empty() { shown } else { described },
            effort: efforts(m["supportedEffortLevels"].as_array().into_iter().flatten()),
            real_name: text(&m["resolvedModel"]),
            earlier: m["overflow"] == true,
            ..Default::default()
        }
    };
    Some(models.iter().map(read).filter(|m| !m.id.is_empty() && m.id != "default").collect())
}

pub(crate) fn codex_questions() -> [Value; 3] {
    [
        json!({"id": 1, "method": "initialize", "params": {"clientInfo": {"name": "app", "title": "app", "version": "1"}}}),
        json!({"method": "initialized"}),
        json!({"id": 2, "method": "model/list", "params": {"limit": 100}}),
    ]
}

pub(crate) fn from_codex(answer: &Value) -> Option<Vec<Model>> {
    if answer["id"] != 2 {
        return None;
    }
    let read = |m: &Value| Model {
        id: text(&m["model"]),
        name: Some(text(&m["displayName"])).filter(|n| !n.is_empty()).unwrap_or_else(|| text(&m["model"])),
        effort: efforts(m["supportedReasoningEfforts"].as_array().into_iter().flatten().map(|e| &e["reasoningEffort"])),
        recommended: m["isDefault"] == true,
        ..Default::default()
    };
    let models = answer["result"]["data"].as_array()?;
    Some(models.iter().filter(|m| m["hidden"] != true).map(read).collect())
}

/// OpenRouter's public list. Only models that see pictures and use tools can make a video.
pub(crate) fn from_openrouter(answer: &Value) -> Vec<Model> {
    let has = |list: &Value, item: &str| list.as_array().is_some_and(|l| l.iter().any(|x| x == item));
    let price = |value: &Value| value.as_str().and_then(|p| p.parse::<f64>().ok()).filter(|p| *p > 0.0);
    let mut models: Vec<Model> = Vec::new();
    for m in answer["data"].as_array().into_iter().flatten() {
        let shape = &m["architecture"];
        let able = has(&m["supported_parameters"], "tools")
            && has(&shape["input_modalities"], "image")
            && has(&shape["output_modalities"], "text");
        let (Some(input), Some(output), true) =
            (price(&m["pricing"]["prompt"]), price(&m["pricing"]["completion"]), able)
        else {
            continue;
        };
        models.push(Model {
            id: text(&m["id"]),
            name: Some(text(&m["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| text(&m["id"])),
            effort: efforts(m["reasoning"]["supported_efforts"].as_array().into_iter().flatten()),
            price: Some((input, output)),
            released: m["created"].as_i64().or(Some(0)),
            ..Default::default()
        });
    }
    models.sort_by_key(|m| std::cmp::Reverse(m.released));
    let offered: HashSet<&str> = models.iter().map(|m| m.id.as_str()).collect();
    let levels = LEVELS.iter().filter(|(_, pair)| pair.iter().all(|id| offered.contains(id))).map(|(name, _)| Model {
        id: (*name).into(),
        name: (*name).into(),
        effort: vec![Effort::Low, Effort::Medium, Effort::High],
        level: true,
        ..Default::default()
    });
    levels.collect::<Vec<_>>().into_iter().chain(models).collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn efforts<'a>(ids: impl Iterator<Item = &'a Value>) -> Vec<Effort> {
    let mut found: Vec<Effort> = ids.filter_map(|id| Effort::parse(id.as_str()?)).collect();
    found.sort();
    found.dedup();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agy_lines_are_grouped_by_model() {
        let models = from_agy(
            "gemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-low\tGemini 4 Neon (Low)\nnot a model\nx-1.5-max\tX 1.5 (Max)\n",
        );
        assert_eq!(models.len(), 2);
        assert_eq!((models[0].id.as_str(), models[0].name.as_str()), ("gemini-4-neon", "Gemini 4 Neon"));
        assert_eq!(models[0].effort, [Effort::Low, Effort::High]);
    }

    #[test]
    fn claude_names_always_carry_a_version() {
        let answer = json!({"response": {"response": {"models": [
            {"value": "default", "displayName": "Default"},
            {"value": "opus", "displayName": "Opus", "description": "Opus 5.6 with 1M context · Best", "resolvedModel": "claude-opus-5-6", "supportedEffortLevels": ["max", "low", "odd"]},
            {"value": "old", "displayName": "Sonnet 4", "description": "x", "overflow": true}]}}});
        let models = from_claude(&answer).unwrap();
        assert_eq!(models.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["Opus 5.6", "Sonnet 4"]);
        assert_eq!(models[0].effort, [Effort::Low, Effort::Max]);
        assert!(models[1].earlier && from_claude(&json!({"type": "system"})).is_none());
    }

    #[test]
    fn codex_hides_what_it_says_is_hidden() {
        let answer = json!({"id": 2, "result": {"data": [{"model": "a", "hidden": true}, {"model": "b", "isDefault": true, "supportedReasoningEfforts": [{"reasoningEffort": "xhigh"}]}]}});
        let models = from_codex(&answer).unwrap();
        assert_eq!((models.len(), models[0].name.as_str(), models[0].recommended), (1, "b", true));
        assert_eq!(models[0].effort, [Effort::ExtraHigh]);
        assert!(from_codex(&json!({"id": 1})).is_none());
    }

    #[test]
    fn openrouter_levels_need_both_models() {
        let model = |id: &str, tools: &str, at: i64| json!({"id": id, "supported_parameters": [tools], "architecture": {"input_modalities": ["image"], "output_modalities": ["text"]}, "pricing": {"prompt": "0.000001", "completion": "0.000005"}, "created": at});
        let list = json!({"data": [model("anthropic/claude-haiku-5.5", "tools", 1), model("anthropic/claude-sonnet-5.6", "tools", 2), model("no/tools", "x", 3)]});
        let models = from_openrouter(&list);
        assert_eq!(
            models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(),
            ["balanced", "anthropic/claude-sonnet-5.6", "anthropic/claude-haiku-5.5"]
        );
        assert_eq!(models[1].price, Some((0.000001, 0.000005)));
        assert!(from_openrouter(&Value::Null).is_empty());
    }
}
