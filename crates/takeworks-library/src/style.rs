//! Channel style: who the videos talk to, plus lines the agent always remembers.
//!
//! Each project has its own style and one more is shared by every video. A new video takes a
//! [`Snapshot`], so editing a style never changes older videos.

use serde::{Deserialize, Serialize};

use crate::{Error, Library, Project, ProjectEdit, Result, layout, store, text::one_line};

const MAX_RULES: usize = 40;
pub(crate) const MAX_RULE_CHARS: usize = 240;
pub(crate) const MAX_WHO_CHARS: usize = 400;

/// One line the agent always follows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    /// Stays the same when the text is edited. Empty for a new line.
    #[serde(default)]
    pub id: String,
    /// What to follow.
    #[serde(rename = "t")]
    pub text: String,
    /// The video this line was learned from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_video: Option<String>,
}

/// The style shared by every video.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    /// Who the videos talk to.
    pub who: String,
    /// Lines every video follows.
    pub rules: Vec<Rule>,
}

/// A change to the shared style. Missing fields stay as they are.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct StyleEdit {
    /// New audience.
    pub who: Option<String>,
    /// New list of lines.
    pub rules: Option<Vec<Rule>>,
}

/// The style a new video starts with and keeps.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    /// Project name, empty for a video outside any project.
    pub name: String,
    /// Who the video talks to.
    pub who: String,
    /// The project's own lines.
    pub rules: Vec<String>,
    /// Shared lines the project did not turn off.
    pub shared: Vec<String>,
}

/// Tidies the lines, drops empty and repeated ones, and gives new lines an id.
pub(crate) fn clean_rules(rules: &[Rule]) -> Result<Vec<Rule>> {
    let mut kept: Vec<Rule> = Vec::new();
    for rule in rules {
        let text = one_line(&rule.text, MAX_RULE_CHARS);
        if text.is_empty() || kept.iter().any(|k| k.text.to_lowercase() == text.to_lowercase()) {
            continue;
        }
        let mut id = one_line(&rule.id, 24);
        if id.is_empty() {
            id = format!("r{:.0}{}", store::now() * 1e6, kept.len());
        }
        let from_video = rule.from_video.as_deref().map(|v| one_line(v, 160)).filter(|v| !v.is_empty());
        kept.push(Rule { id, text, from_video });
    }
    if kept.len() > MAX_RULES { Err(Error::TooManyRules(MAX_RULES)) } else { Ok(kept) }
}

impl Library {
    /// The style shared by every video.
    pub fn shared_style(&self) -> Result<Style> {
        store::read_or_default(&self.user.join(layout::STYLE))
    }

    /// Changes the shared style and returns the result.
    pub fn edit_shared_style(&self, edit: &StyleEdit) -> Result<Style> {
        let _turn = self.write_turn();
        let mut style = self.shared_style()?;
        if let Some(who) = &edit.who {
            style.who = one_line(who, MAX_WHO_CHARS);
        }
        if let Some(rules) = &edit.rules {
            style.rules = clean_rules(rules)?;
        }
        store::write_json(&self.user.join(layout::STYLE), &style)?;
        Ok(style)
    }

    /// Adds one line to a project, or to the shared style when `project` is `None`. Returns the id
    /// of the line. A line that is already there is not added twice.
    pub fn remember_rule(&self, project: Option<&str>, text: &str, from_video: &str) -> Result<String> {
        let mut rules = self.rules(project)?;
        let text = one_line(text, MAX_RULE_CHARS);
        if let Some(same) = rules.iter().find(|r| r.text.to_lowercase() == text.to_lowercase()) {
            return Ok(same.id.clone());
        }
        let id = format!("r{:.0}", store::now() * 1e6);
        let from_video = Some(one_line(from_video, 160)).filter(|v| !v.is_empty());
        rules.push(Rule { id: id.clone(), text, from_video });
        self.set_rules(project, rules)?;
        Ok(id)
    }

    /// Takes one line out again.
    pub fn forget_rule(&self, project: Option<&str>, id: &str) -> Result<()> {
        let mut rules = self.rules(project)?;
        rules.retain(|r| r.id != id);
        self.set_rules(project, rules)
    }

    fn rules(&self, project: Option<&str>) -> Result<Vec<Rule>> {
        match project {
            Some(id) => Ok(self.project(id)?.ok_or(Error::NoSuchProject)?.rules),
            None => Ok(self.shared_style()?.rules),
        }
    }

    fn set_rules(&self, project: Option<&str>, rules: Vec<Rule>) -> Result<()> {
        if let Some(id) = project {
            let edit = ProjectEdit { id: Some(id.to_owned()), rules: Some(rules), ..ProjectEdit::default() };
            self.save_project(&edit, || Err(Error::UnknownVoice)).map(drop)
        } else {
            self.edit_shared_style(&StyleEdit { who: None, rules: Some(rules) }).map(drop)
        }
    }

    /// What a new video follows, or `None` when nothing is set. Pass its project, if it has one.
    pub fn style_snapshot(&self, project: Option<&Project>) -> Result<Option<Snapshot>> {
        let shared = self.shared_style()?;
        let is_on = |rule: &&Rule| !project.is_some_and(|p| p.off.contains(&rule.id));
        let snapshot = Snapshot {
            name: project.map(|p| p.name.clone()).unwrap_or_default(),
            who: project.map(|p| p.who.clone()).filter(|w| !w.is_empty()).unwrap_or(shared.who.clone()),
            rules: project.map(|p| p.rules.iter().map(|r| r.text.clone()).collect()).unwrap_or_default(),
            shared: shared.rules.iter().filter(is_on).map(|r| r.text.clone()).collect(),
        };
        let empty = snapshot.who.is_empty() && snapshot.rules.is_empty() && snapshot.shared.is_empty();
        Ok((!empty).then_some(snapshot))
    }
}
