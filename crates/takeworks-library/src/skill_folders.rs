//! Skills passed on as folders: one saved to give away, one received and added.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{
    Error, Library, Result, Template, layout,
    templates::{copy_demo_pictures, pictures, read_as, write_to},
    text::{limit, slug},
};

/// A `SKILL.md` larger than this is not one.
const LARGEST_SKILL: u64 = 64 * 1024;

impl Library {
    /// Adds a skill somebody sent as a folder to the user's own, and returns its slug. Only `SKILL.md` and the demo
    /// pictures are taken: a page from a stranger is never handed to an agent.
    pub fn add_skill_folder(&self, from: &Path) -> Result<String> {
        let is_skill = fs::metadata(from.join(layout::SKILL)).is_ok_and(|file| file.len() <= LARGEST_SKILL);
        let folder_name = slug(&from.file_name().unwrap_or_default().to_string_lossy());
        let known = Some(limit(&folder_name, 36)).filter(|name| !name.is_empty()).unwrap_or_else(|| "skill".into());
        let mut skill = if is_skill { read_as(from, known, false)? } else { None }.ok_or(Error::NotASkill)?;
        for picture in pictures(from, layout::DEMO) {
            image::open(picture).map_err(|_| Error::NotASkill)?;
        }

        let _turn = self.write_turn();
        let all = self.templates()?;
        let is_taken = |name: &str| all.iter().any(|t| t.name.to_lowercase() == name.to_lowercase());
        let name = std::mem::take(&mut skill.name);
        let numbered = (2..).map(|n| format!("{} {n}", limit(&name, 36)));
        skill.name = std::iter::once(name.clone()).chain(numbered).find(|name| !is_taken(name)).unwrap_or(name);
        let base = skill.slug.trim_matches('-').to_owned();
        let numbered = (2..).map(|n| format!("{base}-{n}"));
        let is_free = |slug: &String| all.iter().all(|t| t.slug != *slug) && !self.own_folder(slug).exists();
        skill.slug = std::iter::once(base.clone()).chain(numbered).find(is_free).unwrap_or(base);
        skill.from_video.clear();

        copy_demo_pictures(from, &self.own_folder(&skill.slug))?;
        self.write_template(&skill)?;
        Ok(skill.slug)
    }

    /// Writes a skill into a new folder inside `into`, to be sent to somebody. What it was learned from stays here.
    pub fn save_skill_folder(&self, slug: &str, into: &Path) -> Result<PathBuf> {
        let skill = self.template(slug)?.ok_or(Error::NoSuchTemplate)?;
        let from = if skill.own { self.own_folder(slug) } else { self.shared_folder(slug) };
        let numbered = (2..).map(|n| format!("{slug}-{n}"));
        let free = std::iter::once(slug.to_owned()).chain(numbered).find(|name| !into.join(name).exists());
        let skill = Template { slug: free.unwrap_or_else(|| slug.to_owned()), from_video: String::new(), ..skill };
        let target = into.join(&skill.slug);
        copy_demo_pictures(&from, &target)?;
        write_to(into, &skill)?;
        Ok(target)
    }
}
