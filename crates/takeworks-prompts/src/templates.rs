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

/// Built-in motion B-roll skill slug for talking-head cutaway/panel wiring.
const MOTION_BROLL: &str = "motion-broll";

/// The look of a template, with the files that come with it.
pub fn look_text(studio: &Studio, template: &ChosenTemplate) -> String {
    let mut text = template.look.clone();
    if studio.template(&template.slug).is_some_and(|t| t.pack == Kit::Paintings.id()) {
        text += "\nThere is a ready-made kit for this style: read paintings.md and follow it.";
    }
    if template.slug == MOTION_BROLL {
        text += "\nMotion B-roll timing and placement: align every morph, click, row reveal, and bar fill to exact spoken word timestamps — read word times from narration.json on drawn pages, or run hear_words and read \"words\" (30 fps) in timeline.json when working on talking-head timeline clips. Inspect clips/<clip>-look.jpg before placing any graphic to decide per beat between a full-frame cutaway (speaker fills the frame; 3 to 10s, leaving at least 2s of face between cutaways) and a side-panel overlay (speaker sits off-center or in PiP; place a clean floating card in the empty space without covering the speaker's face).";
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use takeworks_library::{ChosenTemplate, Library};
    use takeworks_video::{Language, Video, Videos};

    use super::*;
    use crate::{draw, is_promo, requested_seconds};

    fn studio_with_built_ins() -> (Library, Videos) {
        let built_in = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
        let empty = std::env::temp_dir().join("takeworks-prompts-test-empty");
        let library = Library::new(built_in, empty.join("user"));
        let videos = Videos::new(empty.join("videos"));
        (library, videos)
    }

    fn chosen(library: &Library, slug: &str) -> ChosenTemplate {
        let t = library.template(slug).unwrap().unwrap_or_else(|| panic!("missing built-in skill {slug}"));
        ChosenTemplate {
            slug: t.slug,
            name: t.name,
            story: t.story,
            look: t.look,
            captions: t.captions,
            rules: t.rules,
        }
    }

    #[test]
    fn explainer_skills_load_with_launch_pack_and_promo_defaults() {
        let (library, videos) = studio_with_built_ins();
        let templates = library.templates().unwrap();
        let studio = Studio {
            library: &library,
            templates,
            videos: &videos,
            language: Language::English,
            photo_program: Path::new("./tw").to_owned(),
        };
        for (slug, clock) in [("product-journey", 18), ("hype-launch", 15), ("product-demo", 60)] {
            let t = studio.template(slug).unwrap_or_else(|| panic!("missing {slug}"));
            assert!(t.built_in && t.english.is_some(), "{slug} should be built-in with English & Vietnamese names");
            assert_eq!(t.pack, "launch", "{slug}");
            assert_eq!(t.story_type, "promo", "{slug}");
            assert!(!t.story.is_empty() && !t.look.is_empty() && !t.captions.is_empty(), "{slug}");
            let video =
                Video { idea: "Demo my app".into(), templates: vec![chosen(&library, slug)], ..Video::default() };
            assert_eq!(Kit::for_look(&studio, &video), Some(Kit::Launch), "{slug}");
            assert!(is_promo(&studio, &video), "{slug}");
            assert_eq!(requested_seconds(&studio, &video), Some(clock), "{slug}");
        }
    }

    #[test]
    fn motion_broll_wires_word_timing_and_cutaway_vs_panel_guidance() {
        let (library, videos) = studio_with_built_ins();
        let templates = library.templates().unwrap();
        let studio = Studio {
            library: &library,
            templates,
            videos: &videos,
            language: Language::English,
            photo_program: Path::new("./tw").to_owned(),
        };
        let t = studio.template("motion-broll").expect("motion-broll skill");
        assert!(t.built_in && t.english.is_some());
        assert!(!t.story.is_empty() && !t.look.is_empty() && !t.rules.is_empty());

        let video = Video {
            name: "Talking head".into(),
            idea: "Add motion B-roll".into(),
            duration: 45.0,
            templates: vec![chosen(&library, "motion-broll")],
            ..Video::default()
        };
        let prompt = draw(&studio, &video, "");
        assert!(prompt.contains("hear_words") && prompt.contains("narration.json"));
        assert!(prompt.contains("full-frame cutaway") && prompt.contains("side-panel overlay"));
    }
}
