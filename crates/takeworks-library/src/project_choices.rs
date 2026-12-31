//! What a new video takes over from its project and from the shared style.

use serde::Serialize;

use crate::{ChosenTemplate, Library, Result, Snapshot};

/// Echo used when a line asks for one, in dB. An agent reads the lines later and sets it properly.
const USUAL_ECHO: i32 = -18;

/// Fields a new video starts with. The names are the ones in the video's file.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ProjectChoices {
    /// Project id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    /// Style to follow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<Snapshot>,
    /// Echo of the voice, in dB.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverb: Option<i32>,
    /// Channel name on screen.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// ElevenLabs voice.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub eleven_voice: String,
    /// ElevenLabs voice for English.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub english_voice: String,
    /// Song for videos with a beat section.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub project_music: String,
}

impl Library {
    /// The choices of a project for a new video, and the templates to use. `tagged` are the
    /// templates named in the idea: they win over the project's own of the same kind.
    pub fn project_choices(
        &self,
        project: Option<&str>,
        tagged: &[ChosenTemplate],
        skip_style: bool,
    ) -> Result<(ProjectChoices, Vec<ChosenTemplate>)> {
        let project = project.map(|id| self.project(id)).transpose()?.flatten();
        let style = if skip_style { None } else { self.style_snapshot(project.as_ref())? };
        let mut choices = ProjectChoices {
            reverb: style.as_ref().is_some_and(Snapshot::asks_echo).then_some(USUAL_ECHO),
            channel: style.as_ref().map(Snapshot::channel_name).unwrap_or_default(),
            style,
            ..ProjectChoices::default()
        };
        let Some(project) = project else { return Ok((choices, tagged.to_vec())) };

        let mut templates = Vec::new();
        if let Some(template) = self.template(&project.template)? {
            let mut own = ChosenTemplate::from(&template);
            let is_tagged = |part: fn(&ChosenTemplate) -> &String| tagged.iter().any(|t| !part(t).is_empty());
            let taken = [is_tagged(|t| &t.story), is_tagged(|t| &t.look), is_tagged(|t| &t.captions)];
            let mut lost = false;
            for (field, taken) in [&mut own.story, &mut own.look, &mut own.captions].into_iter().zip(taken) {
                if taken && !field.is_empty() {
                    field.clear();
                    lost = true;
                }
            }
            // a template that lost its story, look and captions would only leave a layout nobody chose
            if !lost || [&own.story, &own.look, &own.captions].iter().any(|part| !part.is_empty()) {
                templates.push(own);
            }
        }
        templates.extend_from_slice(tagged);

        choices.project = Some(project.id);
        choices.eleven_voice = project.eleven_voice;
        choices.english_voice = project.english_voice;
        // only videos with a beat section play it, the others use the built-in soft music
        if !project.music.is_empty() && self.track(&project.music)?.is_some() {
            choices.project_music = project.music;
        }
        Ok((choices, templates))
    }
}
