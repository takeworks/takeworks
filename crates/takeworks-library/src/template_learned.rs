//! Templates learned from somebody else's video, and the pictures that show what a template looks like.

use std::{fs, path::PathBuf};

use serde::Serialize;

use crate::{
    Library, Result, Template, layout, store,
    templates::{Details, pictures, section, write_pictures},
    text::{limit, slug},
};

/// Longest name of a learned template, so that a number still fits behind it.
const MAX_NAME: usize = 36;

/// Where a template was learned, with what was measured there.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Reference {
    /// Address, empty for a file.
    pub url: String,
    /// Title of the video.
    pub name: String,
    /// Who published it.
    pub channel: String,
    /// Name of the site.
    #[serde(rename = "story")]
    pub site: String,
    /// Length in seconds.
    pub duration: f64,
    /// How many seconds were studied.
    #[serde(rename = "learned")]
    pub studied: f64,
    /// Width and height in pixels, as `1080x1920`.
    #[serde(rename = "aspect")]
    pub size: String,
    /// Shots in the studied part.
    #[serde(rename = "scenes")]
    pub shots: usize,
    /// The usual length of a shot in seconds.
    pub pace: f64,
}

/// What an agent wrote about a video.
#[derive(Debug, Clone, Default)]
#[allow(missing_docs, reason = "same fields as Template")]
pub struct LearnedTemplate {
    pub name: String,
    pub description: String,
    pub story: String,
    pub look: String,
    pub palette: Vec<String>,
    /// What the user has to bring for such a video.
    pub needs: Vec<String>,
    /// Where it was learned.
    pub reference: Reference,
    /// Pictures of its shots.
    pub frames: Vec<PathBuf>,
}

impl Library {
    /// Adds a learned template under a name that is still free, and returns its slug. The frames stay on this
    /// computer: they show the user what the template was learned from.
    pub fn add_learned_template(&self, new: &LearnedTemplate) -> Result<String> {
        let _turn = self.write_turn();
        let all = self.templates()?;
        let base = limit(new.name.trim(), MAX_NAME);
        let short = |name: &str| limit(&slug(name), 32).trim_matches('-').to_owned();
        let is_taken = |name: &str| {
            all.iter()
                .any(|t| [&t.slug, &slug(&t.name)].iter().any(|other| **other == slug(name) || **other == short(name)))
        };
        let numbered = (2..).map(|n| format!("{base} {n}"));
        let first = limit(new.name.trim(), 40);
        let name = std::iter::once(first).chain(numbered).find(|name| !is_taken(name)).unwrap_or_default();

        let slug = short(&name);
        let folder = self.own_folder(&slug);
        write_pictures(&new.frames, &folder, layout::REFERENCE)?;
        store::write_json(&folder.join(layout::REFERENCE_VIDEOS), &[&new.reference])?;
        self.write_template(&Template {
            slug: slug.clone(),
            name,
            description: limit(new.description.trim(), 120),
            story: section(&new.story),
            look: section(&new.look),
            palette: new.palette.clone(),
            details: Some(Details { needs: new.needs.clone(), ..Details::default() }),
            ..Template::default()
        })?;
        Ok(slug)
    }

    /// Replaces the pictures that show what one of the user's templates looks like.
    pub fn set_demo_pictures(&self, slug: &str, pictures: &[PathBuf]) -> Result<()> {
        let _turn = self.write_turn();
        self.write_demo_pictures(slug, pictures)
    }

    /// Gives one of the user's templates these pictures when it has a look but none of its own yet.
    pub fn lend_demo_pictures(&self, slug: &str, pictures: &[PathBuf]) -> Result<()> {
        let _turn = self.write_turn();
        let needs_some = |t: &Template| t.own && !t.look.is_empty() && t.pictures.is_empty();
        if self.template(slug)?.as_ref().is_some_and(needs_some) {
            self.write_demo_pictures(slug, pictures)?;
        }
        Ok(())
    }

    fn write_demo_pictures(&self, slug: &str, new: &[PathBuf]) -> Result<()> {
        let folder = self.own_folder(slug);
        for old in pictures(&folder, layout::DEMO) {
            fs::remove_file(old)?;
        }
        write_pictures(new, &folder, layout::DEMO)
    }

    /// The pictures of one of the user's templates, its own first, then those it was learned from.
    pub fn template_pictures(&self, slug: &str) -> Vec<PathBuf> {
        let folder = self.own_folder(slug);
        [layout::DEMO, layout::REFERENCE].iter().flat_map(|part| pictures(&folder, part)).collect()
    }

    /// The pictures that show what one of the user's templates makes.
    pub fn demo_pictures(&self, slug: &str) -> Vec<PathBuf> {
        pictures(&self.own_folder(slug), layout::DEMO)
    }

    /// The finished page that one of the user's templates was saved from.
    pub fn saved_page(&self, slug: &str) -> Option<PathBuf> {
        Some(self.own_folder(slug).join(layout::EXAMPLE_PAGE)).filter(|page| page.is_file())
    }

    /// A new folder for work on a template. The caller removes it.
    pub fn new_work_folder(&self) -> Result<tempfile::TempDir> {
        let parent = self.user.join(layout::WORK);
        fs::create_dir_all(&parent)?;
        Ok(tempfile::Builder::new().prefix("work-").tempdir_in(parent)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_learned_template_gets_a_free_name_and_its_frames() {
        let (home, built_in) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let library = Library::new(built_in.path(), home.path());
        let frame = built_in.path().join("a.jpg");
        fs::write(&frame, "frame").unwrap();
        let new = LearnedTemplate {
            name: "Paper Cut".into(),
            description: "For stories".into(),
            look: "## Paper\nlayers".into(),
            palette: vec!["#112233".into()],
            needs: vec!["your own voice".into()],
            reference: Reference { name: "Some video".into(), pace: 2.5, ..Reference::default() },
            frames: vec![frame.clone(), frame.clone()],
            ..LearnedTemplate::default()
        };
        assert_eq!(library.add_learned_template(&new).unwrap(), "paper-cut");
        assert_eq!(library.add_learned_template(&new).unwrap(), "paper-cut-2");
        let saved = library.template("paper-cut-2").unwrap().unwrap();
        assert_eq!((saved.name.as_str(), saved.look.as_str(), saved.own), ("Paper Cut 2", "Paper\nlayers", true));
        let details = saved.details.unwrap();
        assert_eq!((details.needs, details.ref_frames.len()), (new.needs, 2));
        assert_eq!(details.references[0]["pace"], 2.5);

        library.lend_demo_pictures("paper-cut", std::slice::from_ref(&frame)).unwrap();
        fs::write(&frame, "another").unwrap();
        library.lend_demo_pictures("paper-cut", std::slice::from_ref(&frame)).unwrap();
        let pictures = library.template_pictures("paper-cut");
        assert_eq!((pictures.len(), fs::read(&pictures[0]).unwrap()), (3, b"frame".to_vec()));
        library.set_demo_pictures("paper-cut", &[frame]).unwrap();
        assert_eq!(fs::read(&library.template_pictures("paper-cut")[0]).unwrap(), b"another");
        // a template that does not exist gets no folder
        library.lend_demo_pictures("gone", &pictures).unwrap();
        assert!(!library.own_folder("gone").exists());
    }
}
