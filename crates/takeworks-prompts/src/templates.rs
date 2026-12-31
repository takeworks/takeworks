//! What the chosen templates tell the agents.

use takeworks_library::ChosenTemplate;
use takeworks_page::captions::CaptionStyle;
use takeworks_video::Video;

use crate::{Studio, style};

/// A ready-made builder some templates bring along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kit {
    /// Classic paintings with word-by-word text.
    Paintings,
    /// Moving scenes for a product launch.
    Launch,
}

impl Kit {
    /// The kit of the first template that has this part.
    fn of(studio: &Studio, video: &Video, part: fn(&ChosenTemplate) -> &String) -> Option<Self> {
        let packs = video.templates.iter().filter(|t| !part(t).is_empty()).filter_map(|t| studio.template(&t.slug));
        match packs.map(|t| t.pack.as_str()).find(|pack| !pack.is_empty())? {
            "paintings" => Some(Self::Paintings),
            "launch" => Some(Self::Launch),
            _ => None,
        }
    }

    /// The kit for the pictures of a video.
    pub fn for_look(studio: &Studio, video: &Video) -> Option<Self> {
        Self::of(studio, video, |t| &t.look)
    }

    /// The kit for the narration of a video.
    pub fn for_story(studio: &Studio, video: &Video) -> Option<Self> {
        Self::of(studio, video, |t| &t.story)
    }

    /// Its name on disk.
    pub fn id(self) -> &'static str {
        match self {
            Self::Paintings => "paintings",
            Self::Launch => "launch",
        }
    }
}

/// The look of a template, with the files that come with it.
pub fn look_text(studio: &Studio, template: &ChosenTemplate) -> String {
    let mut text = template.look.clone();
    if studio.template(&template.slug).is_some_and(|t| t.pack == Kit::Paintings.id()) {
        text += "\nThere is a ready-made kit for this style: read paintings.md and follow it.";
    }
    if studio.library.template_page(template).is_some() {
        text += &format!(
            "\nThe original page of this style is style-{}.html in this folder. Read it before you draw to learn how it draws, colours, shades, builds figures and writes movement. Learn the style only: do not copy its scenes, setting, story, numbers or words, and do not edit that file. Rooms and objects are drawn new for this story; reuse a character only when this story is about that character too.",
            template.slug
        );
    }
    text
}

/// Everything the templates and the style say about the pictures.
pub(crate) fn look_brief(studio: &Studio, video: &Video) -> String {
    const MAX_STORY: usize = 1800;
    let mut notes = String::new();
    if let Some(channel) = video.channel.as_ref().filter(|name| !name.is_empty()) {
        let y = if video.has_safe_zone() { 235 } else { 120 };
        notes += &format!(
            "\nCHANNEL NAME the person gave: \"{channel}\". Show it small, on one line, still for the whole video, near the top (around y={y}), not over the main picture. With the paintings.md kit, just fill in the channel field.\n"
        );
    }
    if let Some(captions) = video.templates.iter().rev().map(|t| &t.captions).find(|text| !text.is_empty()) {
        if CaptionStyle::of_video(video, &studio.templates).is_some() {
            notes += "\nCaptions: the app switches them to their own style after you finish. Make plain ones: one <div class=\"clip cap\"> per phrase with only words in it, and no code that moves captions.\n";
        } else {
            notes += &format!(
                "\nCAPTION STYLE the person chose (placement still holds). The time of every word is in narration.json:\n{captions}\n"
            );
        }
    }
    for t in video.templates.iter().filter(|t| !t.rules.is_empty()) {
        notes += &format!(
            "\nLAYOUT RULE the person chose, \"{}\". It holds for the whole video, on top of any style:\n{}\n",
            t.name, t.rules
        );
    }
    if video.style.is_some() {
        notes += &style::brief(video);
        notes += "\n";
    }
    let stories: Vec<String> = video
        .templates
        .iter()
        .filter(|t| !t.story.is_empty())
        .map(|t| t.story.chars().take(MAX_STORY).collect())
        .collect();
    if !stories.is_empty() {
        notes += &format!(
            "\nThe narration follows the template below. Take from it only the PACE and WHAT MUST BE SEEN at each stage (opening seconds, length of each part, when things appear); the narration is finished, do not change it:\n{}\n",
            stories.join("\n")
        );
    }
    let looks: Vec<String> = video
        .templates
        .iter()
        .filter(|t| !t.look.is_empty())
        .map(|t| format!("\"{}\": {}", t.name, look_text(studio, t)))
        .collect();
    if looks.is_empty() {
        return notes;
    }
    format!(
        "\nVISUAL STYLE the person chose. Follow it closely from start to end; where it differs from 'Tell it with pictures', this style wins. The technical frame, captions and the rule about invented facts still hold.\n{}\n{notes}",
        looks.join("\n")
    )
}
