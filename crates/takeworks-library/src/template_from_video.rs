//! Keeping the look or the story of a finished video as a template. No agent is asked.

use std::path::PathBuf;

use serde::Serialize;

use crate::{
    ChosenTemplate, Error, Library, Result, layout,
    palette::seen_colors,
    store,
    templates::{checked_colors, color_look, distinct, recolor, section, write_pictures},
    text::{free_slug, limit, slug},
};

/// Longest look taken over from the template the video itself used.
const MAX_OLD_LOOK: usize = 2500;
/// How much of the script the story part quotes.
const MAX_SCRIPT: usize = 3600;

/// What a template can learn from a finished video.
#[derive(Debug, Clone, Default)]
pub struct VideoLook {
    /// Title of the video.
    pub name: String,
    /// Its page, without the user's edits by hand.
    pub page: String,
    /// A picture of each scene, `None` where it is missing.
    pub pictures: Vec<Option<PathBuf>>,
    /// Its narration, sentence by sentence.
    pub script: Vec<String>,
    /// Templates it used.
    pub templates: Vec<ChosenTemplate>,
}

/// What would be kept, for the user to read and change first.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct TemplateDraft {
    /// Text about the look.
    pub look: String,
    /// Text about the way of telling.
    pub story: String,
    /// Main colours.
    pub palette: Vec<String>,
}

/// How to save a video as a template. Empty texts mean the draft is used.
#[derive(Debug, Clone, Default)]
#[allow(missing_docs, reason = "same fields as Template")]
pub struct TemplateChoice {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub look: String,
    pub story: String,
    /// Colours as (old, new). `None` keeps the ones found.
    pub colours: Option<Vec<(String, String)>>,
    /// Keep the look.
    pub keep_look: bool,
    /// Keep the way of telling.
    pub keep_story: bool,
    /// Which scene is the cover.
    pub cover: usize,
}

impl VideoLook {
    /// What saving this video would keep.
    pub fn draft(&self) -> TemplateDraft {
        let last = |part: fn(&ChosenTemplate) -> &String| {
            self.templates.iter().rev().map(part).find(|text| !text.is_empty()).cloned().unwrap_or_default()
        };
        let old_look = limit(&last(|t| &t.look), MAX_OLD_LOOK);
        let same_style = format!(
            "Same style as the video \"{}\": same materials, line work, shading, character shapes, caption style, pace of movement and scene changes.",
            self.name
        );
        let story = Some(last(|t| &t.story)).filter(|text| !text.is_empty()).unwrap_or_else(|| {
            format!(
                "Tell it the way the script below does: learn how it opens, the order it gives information, sentence length, voice and ending. Do not copy its wording, examples or facts.\n\n{}",
                limit(&self.script.join(" "), MAX_SCRIPT)
            )
        });
        let pictures: Vec<PathBuf> = self.pictures.iter().flatten().cloned().collect();
        TemplateDraft {
            look: if old_look.is_empty() { same_style } else { format!("{old_look}\n{same_style}") },
            story,
            palette: seen_colors(&self.page, &pictures),
        }
    }

    /// The cover and two more scenes spread over the video.
    fn demo_pictures(&self, cover: usize) -> Vec<&PathBuf> {
        let count = self.pictures.len();
        if count == 0 {
            return Vec::new();
        }
        let mut chosen: Vec<usize> = Vec::new();
        for step in [0, (count / 3).max(1), (2 * count / 3).max(1)] {
            let scene = (cover % count + step) % count;
            if !chosen.contains(&scene) {
                chosen.push(scene);
            }
        }
        chosen.into_iter().filter_map(|scene| self.pictures[scene].as_ref()).collect()
    }
}

impl Library {
    /// Saves a finished video as a template, or into one of the user's when the choice names it. Returns its
    /// slug. The page is kept, so an agent can read how it was drawn.
    pub fn save_video_as_template(&self, video: &VideoLook, choice: &TemplateChoice) -> Result<String> {
        let _turn = self.write_turn();
        let all = self.templates()?;
        let name = limit(choice.name.trim(), 40);
        let named = slug(&name);
        if named.is_empty() {
            return Err(Error::TemplateNeedsName);
        }
        if all.iter().any(|t| t.slug != choice.slug && (t.slug == named || slug(&t.name) == named)) {
            return Err(Error::TemplateNameTaken);
        }
        if !choice.keep_look && !choice.keep_story {
            return Err(Error::NothingToKeep);
        }
        if !choice.slug.is_empty() && !all.iter().any(|t| t.slug == choice.slug && t.own) {
            return Err(Error::BuiltInTemplate);
        }
        let new_slug = if choice.slug.is_empty() {
            free_slug(&name, 32, |s| all.iter().any(|t| t.slug == s))
        } else {
            choice.slug.clone()
        };
        let draft = video.draft();
        let colours = choice
            .colours
            .as_deref()
            .map_or_else(|| draft.palette.iter().map(|color| (color.clone(), color.clone())).collect(), checked_colors);
        let chosen = |text: &str, draft: &str| section(if text.is_empty() { draft } else { text });

        let folder = self.own_folder(&new_slug);
        write_pictures(&video.demo_pictures(choice.cover), &folder, layout::DEMO)?;
        let mut template = all.into_iter().find(|t| t.slug == new_slug).unwrap_or_default();
        template.kind.clear();
        template.look = String::new();
        template.palette = Vec::new();
        if choice.keep_look {
            store::write(&folder.join(layout::EXAMPLE_PAGE), recolor(&video.page, &colours).as_bytes())?;
            template.look = section(&color_look(&chosen(&choice.look, &draft.look), &colours));
            template.palette = distinct(&colours);
        }
        template.story = if choice.keep_story { chosen(&choice.story, &draft.story) } else { String::new() };
        template.captions = String::new();
        template.slug.clone_from(&new_slug);
        template.name = name;
        template.description = limit(choice.description.trim(), 120);
        template.from_video.clone_from(&video.name);
        self.write_template(&template)?;
        Ok(new_slug)
    }

    /// The finished page a template was saved from or ships with, when it has a look and the page is still there.
    pub fn template_page(&self, template: &ChosenTemplate) -> Option<PathBuf> {
        if template.look.is_empty() || template.slug.is_empty() {
            return None;
        }
        // a page from the community is never handed to an agent
        let folders = [self.own_folder(&template.slug), self.built_in.join(&template.slug)];
        folders.into_iter().map(|folder| folder.join(layout::EXAMPLE_PAGE)).find(|page| page.is_file())
    }
}
