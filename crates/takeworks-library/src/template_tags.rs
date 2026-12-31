//! Templates named in a sentence with `#`, and the ones a video uses.

use regex::{Captures, RegexBuilder};
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::{Library, Result, Template, layout};

/// The parts of a template a video keeps, so a later change to the template does not touch it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChosenTemplate {
    /// Which template it was.
    pub slug: String,
    /// Its name at that time.
    pub name: String,
    /// How the story is told.
    pub story: String,
    /// What the pictures look like.
    pub look: String,
    /// What the captions look like.
    pub captions: String,
    /// What holds for the whole video, on top of any style.
    #[serde(alias = "layout")]
    pub rules: String,
}

impl From<&Template> for ChosenTemplate {
    fn from(t: &Template) -> Self {
        Self {
            slug: t.slug.clone(),
            name: t.name.clone(),
            story: t.story.clone(),
            look: t.look.clone(),
            captions: t.captions.clone(),
            rules: t.rules.clone(),
        }
    }
}

impl ChosenTemplate {
    /// Whether any part is left.
    pub fn is_empty(&self) -> bool {
        [&self.story, &self.look, &self.captions, &self.rules].iter().all(|part| part.is_empty())
    }
}

/// Adds templates to the ones in use. A new one takes the place of an old one of the same kind: a
/// video has one way of telling, one look and one caption style.
pub fn add_templates(in_use: Vec<ChosenTemplate>, new: &[ChosenTemplate]) -> Vec<ChosenTemplate> {
    new.iter().fold(in_use, |in_use, template| {
        let replaces = |new: &str, old: &mut String| {
            if !new.is_empty() {
                old.clear();
            }
        };
        let mut left: Vec<ChosenTemplate> = in_use
            .into_iter()
            .map(|mut old| {
                replaces(&template.story, &mut old.story);
                replaces(&template.look, &mut old.look);
                replaces(&template.captions, &mut old.captions);
                old
            })
            .filter(|old| !old.is_empty() && (template.rules.is_empty() || old.slug != template.slug))
            .collect();
        left.push(template.clone());
        left
    })
}

impl Library {
    /// Finds `#Template name` and `#template-name` in a sentence. Returns the sentence without them,
    /// and the templates.
    pub fn tagged_templates(&self, text: &str) -> Result<(String, Vec<ChosenTemplate>)> {
        let templates = self.templates()?;
        let mut names: Vec<(String, &Template)> = Vec::new();
        for template in &templates {
            let english = template.english.as_ref().and_then(|e| e["name"].as_str());
            let older = layout::older_slug(&template.slug);
            for name in
                [older, Some(template.slug.as_str()), Some(template.name.as_str()), english].into_iter().flatten()
            {
                let name = name.nfc().collect::<String>().to_lowercase();
                if !name.is_empty() {
                    names.retain(|(known, _)| *known != name);
                    names.push((name, template));
                }
            }
        }
        let text: String = text.nfc().collect();
        if names.is_empty() {
            return Ok((text, Vec::new()));
        }
        // the longest first, so "#Film noir" is not read as "#Film"
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.chars().count()));
        let any = names.iter().map(|(name, _)| regex::escape(name)).collect::<Vec<_>>().join("|");
        let tag = RegexBuilder::new(&format!(r"#({any})")).case_insensitive(true).build();
        let Ok(tag) = tag else { return Ok((text, Vec::new())) };

        let mut found = Vec::new();
        let left = tag.replace_all(&text, |hit: &Captures| {
            let whole = hit.get_match();
            let before = text[..whole.start()].chars().next_back();
            let after = text[whole.end()..].chars().next();
            let stands_alone = before.is_none_or(char::is_whitespace)
                && after.is_none_or(|c| !(c.is_alphanumeric() || c == '_' || c == '-'));
            let name = hit[1].to_lowercase();
            match names.iter().find(|(known, _)| stands_alone && *known == name) {
                Some((_, template)) => {
                    found.push(ChosenTemplate::from(*template));
                    String::new()
                }
                None => whole.as_str().to_owned(),
            }
        });
        Ok((close_gaps(&left).trim().to_owned(), add_templates(Vec::new(), &found)))
    }
}

/// Two or more spaces or tabs in a row become one space.
fn close_gaps(text: &str) -> String {
    let mut out = String::new();
    let mut gap = String::new();
    for c in text.chars() {
        if matches!(c, ' ' | '\t') {
            gap.push(c);
            continue;
        }
        out.push_str(if gap.chars().count() > 1 { " " } else { &gap });
        gap.clear();
        out.push(c);
    }
    out
}
