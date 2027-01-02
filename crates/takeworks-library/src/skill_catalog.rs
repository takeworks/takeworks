//! A compact catalog of the skills an agent may pick on its own, one line each.

use crate::{Template, text::one_line};

/// The skill that keeps words clear of the buttons of the apps. It is a rule, not a whole look.
const SAFE_ZONE: &str = "safezone";
/// The longest description in the catalog.
const SHORT: usize = 120;

/// Whether an agent may choose this skill for a whole video without being asked. Skills with a form of their own
/// need files the request does not carry, and rule-only or caption-only ones do not tell or draw a video.
pub fn is_auto_pickable(template: &Template) -> bool {
    template.slug != SAFE_ZONE && template.fields.is_none() && !(template.story.is_empty() && template.look.is_empty())
}

/// The name of a skill in the language of the app.
pub fn skill_name(template: &Template, english: bool) -> String {
    let shown = template.english.as_ref().filter(|_| english);
    shown.and_then(|shown| shown["name"].as_str()).unwrap_or(&template.name).to_owned()
}

/// One line for every skill an agent may pick: slug, name, description, and when they are there the length, the type
/// and what the user has to bring.
pub fn skill_catalog(templates: &[Template], english: bool) -> String {
    let mut lines = String::new();
    for template in templates.iter().filter(|template| is_auto_pickable(template)) {
        let shown = template.english.as_ref().filter(|_| english);
        let description = shown.and_then(|shown| shown["description"].as_str()).unwrap_or(&template.description);
        let mut line = format!("- {}: {}", template.slug, skill_name(template, english));
        if !description.trim().is_empty() {
            line += &format!(". {}", one_line(description, SHORT));
        }
        if !template.clock.is_empty() {
            line += &format!(" [clock: {}]", template.clock);
        }
        if !template.story_type.is_empty() {
            line += &format!(" [type: {}]", template.story_type);
        }
        let needs = template.details.iter().flat_map(|details| &details.needs).map(|need| one_line(need, SHORT));
        let needs: Vec<String> = needs.collect();
        if !needs.is_empty() {
            line += &format!(" [needs: {}]", needs.join("; "));
        }
        lines += &line;
        lines.push('\n');
    }
    lines
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Field, templates::Details};

    fn skill(slug: &str, name: &str) -> Template {
        Template { slug: slug.into(), name: name.into(), story: "tell".into(), ..Template::default() }
    }

    #[test]
    fn the_catalog_is_one_line_per_skill_in_the_language_of_the_app() {
        let mut vi = skill("chalkboard", "Phấn bảng");
        vi.description = "Vẽ phấn".into();
        vi.english = Some(json!({"name": "Chalkboard", "description": "Chalk on a board"}));
        let mut promo = skill("promo", "Promo");
        promo.description = "Sell something".into();
        promo.clock = "15".into();
        promo.story_type = "promo".into();
        promo.details = Some(Details { needs: vec!["Your product".into(), "Your logo".into()], ..Details::default() });

        let all = [vi, promo];
        let english = skill_catalog(&all, true);
        assert_eq!(
            english,
            "- chalkboard: Chalkboard. Chalk on a board\n- promo: Promo. Sell something [clock: 15] [type: promo] [needs: Your product; Your logo]\n"
        );
        assert!(skill_catalog(&all, false).starts_with("- chalkboard: Phấn bảng. Vẽ phấn\n"));
    }

    #[test]
    fn helpers_and_forms_are_left_out() {
        let mut form = skill("memory-wall", "Memory wall");
        form.fields = Some(Vec::<Field>::new());
        let rule =
            Template { slug: "safezone".into(), name: "SafeZone".into(), rules: "x".into(), ..Template::default() };
        let captions = Template { slug: "hop".into(), name: "Hop".into(), captions: "x".into(), ..Template::default() };
        let mut fake_safe = skill("safezone", "SafeZone");
        fake_safe.look = "look".into();
        let all = [form, rule, captions, fake_safe, skill("explain-it", "Explain it")];
        assert_eq!(skill_catalog(&all, true), "- explain-it: Explain it\n");
    }
}
