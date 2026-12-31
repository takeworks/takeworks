//! Projects: a channel's preset choices. A new video copies them, so editing a project later
//! does not touch older videos.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    Error, Library, Result, layout, store,
    style::{MAX_WHO_CHARS, Rule, clean_rules},
    text::{free_slug, limit, one_line, slug},
};

/// A channel and its preset choices. Empty text means "not chosen".
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// Made from the first name, never changes.
    pub id: String,
    /// Seconds since 1970.
    pub created: f64,
    /// Shown to the user, unique.
    pub name: String,
    /// Template slug.
    pub template: String,
    /// Song code.
    pub music: String,
    /// ElevenLabs voice for the app's main language.
    pub eleven_voice: String,
    /// ElevenLabs voice for English videos.
    pub english_voice: String,
    /// Names of the voices above, by voice id.
    pub voice_names: BTreeMap<String, String>,
    /// Who the videos talk to.
    pub who: String,
    /// Lines every video in the project follows.
    pub rules: Vec<Rule>,
    /// Ids of shared lines this project ignores.
    pub off: Vec<String>,
}

/// A new project, or a change to one when `id` is set. Missing fields stay as they are.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[allow(missing_docs, reason = "same fields as Project")]
pub struct ProjectEdit {
    pub id: Option<String>,
    pub name: Option<String>,
    pub template: Option<String>,
    pub music: Option<String>,
    pub eleven_voice: Option<String>,
    pub english_voice: Option<String>,
    pub who: Option<String>,
    pub rules: Option<Vec<Rule>>,
    pub off: Option<Vec<String>>,
}

/// A project as written on disk. Those made before styles existed keep the channel name and the
/// echo as fields; they become style lines, so nothing the user chose is lost.
#[derive(Deserialize)]
struct Stored {
    #[serde(flatten)]
    project: Project,
    /// Missing in old projects.
    rules: Option<Vec<Rule>>,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    reverb: Option<serde_json::Value>,
}

impl Stored {
    fn upgrade(self) -> Project {
        let line = |id: &str, text: String| Rule { id: id.into(), text, from_video: None };
        let rules = self.rules.unwrap_or_else(|| {
            let channel = self.channel.filter(|x| !x.is_empty());
            let name = channel.map(|x| line("name", format!("Show the channel name “{x}” small at the top")));
            let has_echo = self.reverb.is_some_and(|x| x.as_f64().map_or(x == true, |n| n != 0.0));
            let echo = has_echo.then(|| line("echo", "Let the voice echo, like in a large hall".into()));
            name.into_iter().chain(echo).collect()
        });
        let template = layout::todays_slug(&self.project.template).to_owned();
        Project { rules, template, ..self.project }
    }
}

impl Library {
    /// Every project, oldest first.
    pub fn projects(&self) -> Result<Vec<Project>> {
        let stored: Vec<Stored> = store::read_or_default(&self.user.join(layout::PROJECTS))?;
        Ok(stored.into_iter().map(Stored::upgrade).collect())
    }

    /// The project with this id.
    pub fn project(&self, id: &str) -> Result<Option<Project>> {
        Ok(self.projects()?.into_iter().find(|p| p.id == id))
    }

    /// Creates or changes a project and returns it.
    ///
    /// `voices` lists the account's voices as id and name. It is only called when a voice is
    /// chosen that the project does not know yet, because it may go over the network.
    pub fn save_project<E>(
        &self,
        edit: &ProjectEdit,
        voices: impl FnOnce() -> std::result::Result<BTreeMap<String, String>, E>,
    ) -> std::result::Result<Project, E>
    where
        E: From<Error>,
    {
        let _turn = self.write_turn();
        let mut projects = self.projects()?;
        let position = match edit.id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => Some(projects.iter().position(|p| p.id == id).ok_or(Error::NoSuchProject)?),
            None => None,
        };
        let mut project = position.map(|i| projects[i].clone()).unwrap_or_default();
        apply(edit, &mut project)?;

        let name = slug(&project.name);
        if name.is_empty() {
            return Err(Error::ProjectNeedsName.into());
        }
        if projects.iter().enumerate().any(|(i, p)| Some(i) != position && slug(&p.name) == name) {
            return Err(Error::ProjectNameTaken.into());
        }
        if !project.template.is_empty() && self.template(&project.template)?.is_none() {
            return Err(Error::NoSuchTemplate.into());
        }
        if !project.music.is_empty() && self.track(&project.music)?.is_none() {
            return Err(Error::NoSuchTrack.into());
        }
        name_voices(&mut project, voices)?;

        if let Some(i) = position {
            projects[i] = project.clone();
        } else {
            project.id = free_slug(&project.name, 32, |id| projects.iter().any(|p| p.id == id));
            project.created = store::now();
            projects.push(project.clone());
        }
        store::write_json(&self.user.join(layout::PROJECTS), &projects)?;
        Ok(project)
    }

    /// Forgets a project. Its videos stay, outside any project.
    pub fn remove_project(&self, id: &str) -> Result<()> {
        let _turn = self.write_turn();
        let mut projects = self.projects()?;
        projects.retain(|p| p.id != id);
        store::write_json(&self.user.join(layout::PROJECTS), &projects)
    }
}

fn apply(edit: &ProjectEdit, project: &mut Project) -> Result<()> {
    for (new, field, max) in [
        (&edit.name, &mut project.name, 40),
        (&edit.template, &mut project.template, 40),
        (&edit.music, &mut project.music, 60),
        (&edit.eleven_voice, &mut project.eleven_voice, 60),
        (&edit.english_voice, &mut project.english_voice, 60),
        (&edit.who, &mut project.who, MAX_WHO_CHARS),
    ] {
        if let Some(new) = new {
            *field = one_line(new, max);
        }
    }
    if let Some(rules) = &edit.rules {
        project.rules = clean_rules(rules)?;
    }
    if let Some(off) = &edit.off {
        project.off = off.iter().take(40).map(|id| limit(id, 24)).collect();
    }
    Ok(())
}

/// Keeps a name for exactly the voices in use, so the UI can show them without the network.
fn name_voices<E: From<Error>>(
    project: &mut Project,
    voices: impl FnOnce() -> std::result::Result<BTreeMap<String, String>, E>,
) -> std::result::Result<(), E> {
    let chosen: Vec<String> =
        [&project.eleven_voice, &project.english_voice].into_iter().filter(|v| !v.is_empty()).cloned().collect();
    if chosen.iter().any(|id| !project.voice_names.contains_key(id)) {
        project.voice_names.extend(voices()?);
        if chosen.iter().any(|id| !project.voice_names.contains_key(id)) {
            return Err(Error::UnknownVoice.into());
        }
    }
    project.voice_names.retain(|id, _| chosen.contains(id));
    Ok(())
}
