//! Templates from the community site, kept on this computer so they work without a connection.

use std::{collections::HashMap, fs, path::Path};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Library, Result, layout, store,
    templates::{COLOR, Details, Template, copy_demo_pictures, section, write_to},
    text::{limit, one_line},
};

const MOST_TEMPLATES: usize = 2000;
const MOST_PICTURES: usize = 6;

/// What this computer has from the site.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Community {
    /// Tag of the list, sent back to the site so an unchanged list costs nothing.
    pub tag: String,
    /// Version of each template, by slug.
    pub versions: HashMap<String, String>,
}

/// One template as the site describes it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[allow(missing_docs, reason = "same fields as Template")]
pub struct CommunityTemplate {
    pub slug: String,
    pub version: String,
    pub author: String,
    pub name: String,
    pub description: String,
    pub story: String,
    pub look: String,
    pub captions: String,
    pub rules: String,
    pub kind: String,
    pub pack: String,
    pub clock: String,
    #[serde(rename = "type")]
    pub story_type: String,
    pub palette: Vec<String>,
    pub needs: Vec<String>,
    pub en: Option<Value>,
    /// Addresses of the demo pictures on the site.
    pub pictures: Vec<String>,
}

/// How the site calls the kit `paintings`. Older versions of the app read the same list.
const SITE_PAINTINGS: &str = "tranh";

/// The name a kit has on the site.
pub fn pack_on_site(pack: &str) -> &str {
    if pack == "paintings" { SITE_PAINTINGS } else { pack }
}

impl CommunityTemplate {
    /// Whether the short name and version are safe to use in file names, and there is something to show.
    pub fn is_usable(&self) -> bool {
        let plain = |text: &str, most: usize| {
            (1..=most).contains(&text.len())
                && text.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        };
        plain(&self.slug, 40)
            && plain(&self.version, 40)
            && !self.name.trim().is_empty()
            && self.pictures.len() <= MOST_PICTURES
    }

    fn into_template(self) -> Template {
        let setting = |text: &str| limit(&one_line(text, 24), 24);
        Template {
            name: limit(&one_line(&self.name, 40), 40),
            description: limit(&one_line(&self.description, 120), 120),
            story: section(&self.story),
            look: section(&self.look),
            captions: section(&self.captions),
            rules: section(&self.rules),
            kind: setting(&self.kind),
            pack: if self.pack == SITE_PAINTINGS { "paintings".into() } else { setting(&self.pack) },
            clock: setting(&self.clock),
            files: None,
            story_type: setting(&self.story_type),
            author: limit(&one_line(&self.author, 40), 40),
            palette: self
                .palette
                .iter()
                .filter_map(|c| COLOR.find(c))
                .map(|m| m.as_str().to_owned())
                .take(10)
                .collect(),
            details: Some(Details { needs: self.needs, ..Details::default() }),
            english: self.en.filter(|english| english["name"].is_string()),
            slug: self.slug,
            ..Default::default()
        }
    }
}

impl Library {
    /// What came from the site last time.
    pub fn community(&self) -> Community {
        let Some(folder) = &self.community else { return Community::default() };
        store::read_or_default(&folder.join(layout::COMMUNITY)).unwrap_or_default()
    }

    /// Replaces everything from the site in one step. `pictures` holds the new pictures by slug; a template that is not
    /// in it keeps the ones already here, so only changed templates are downloaded again.
    pub fn replace_community(
        &self,
        tag: &str,
        templates: Vec<CommunityTemplate>,
        pictures: &HashMap<String, Vec<Vec<u8>>>,
    ) -> Result<()> {
        let Some(folder) = &self.community else { return Ok(()) };
        let _turn = self.write_turn();
        let new = folder.with_extension("new");
        clear(&new)?;
        fs::create_dir_all(&new)?;
        let mut known = Community { tag: tag.to_owned(), ..Default::default() };
        for template in templates.into_iter().filter(CommunityTemplate::is_usable).take(MOST_TEMPLATES) {
            let slug = template.slug.clone();
            let target = new.join(&slug);
            match pictures.get(&slug) {
                Some(files) => {
                    for (i, file) in files.iter().enumerate() {
                        store::write(&target.join(layout::DEMO).join(format!("{}.jpg", i + 1)), file)?;
                    }
                }
                None => copy_demo_pictures(&folder.join(&slug), &target)?,
            }
            known.versions.insert(slug, template.version.clone());
            write_to(&new, &template.into_template())?;
        }
        store::write_json(&new.join(layout::COMMUNITY), &known)?;

        let old = folder.with_extension("old");
        clear(&old)?;
        if folder.is_dir() {
            fs::rename(folder, &old)?;
        }
        if let Err(problem) = fs::rename(&new, folder) {
            // better yesterday's templates than none
            let _ = fs::rename(&old, folder);
            return Err(problem.into());
        }
        // a picture may still be open on Windows; the next update clears it
        let _ = clear(&old);
        Ok(())
    }
}

fn clear(folder: &Path) -> std::io::Result<()> {
    if folder.is_dir() { fs::remove_dir_all(folder) } else { Ok(()) }
}
