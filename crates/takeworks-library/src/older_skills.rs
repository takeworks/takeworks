//! Moves templates from before each had a folder with a `SKILL.md`. They were `name.md` next to a folder `name`.

use std::{fs, path::Path};

use serde_json::Value;

use crate::{Library, Result, layout, store, templates::write_pictures};

/// Where the files from before stay, so nothing is lost.
const BEFORE: &str = "skills-before-folders";
const OLD_PAGE: &str = "ban-dung.html";
const OLD_DETAILS: [&str; 2] = ["details.json", "mau.json"];
/// How demo pictures were named, newest first.
const OLD_DEMOS: [&str; 2] = ["demo-", "anh-"];
const OLD_REFERENCE: &str = "ref-";
const OLD_TEXTS: &str = "before";

impl Library {
    /// Gives every template the user made its own folder, and returns how many were moved. Safe to call at every start.
    pub fn move_older_skills(&self) -> Result<usize> {
        let _turn = self.write_turn();
        let mut moved = 0;
        for file in fs::read_dir(&self.user).into_iter().flatten().flatten().map(|file| file.path()) {
            let is_text = file.extension().is_some_and(|end| end == "md") && file.is_file();
            let Some(slug) = file.file_stem().and_then(|name| name.to_str()).filter(|_| is_text) else { continue };
            let new = self.own_folder(slug);
            if !new.join(layout::SKILL).is_file() {
                convert(&file, &new)?;
            }
            let kept = self.user.join(BEFORE);
            fs::create_dir_all(&kept)?;
            let folder = file.with_extension("");
            if folder.is_dir() {
                fs::rename(&folder, kept.join(slug))?;
            }
            fs::rename(&file, kept.join(format!("{slug}.md")))?;
            moved += 1;
        }
        Ok(moved)
    }
}

/// Copies one template into its new folder. The text comes last: a folder without it is not a template yet.
fn convert(file: &Path, new: &Path) -> Result<()> {
    let old = file.with_extension("");
    let details = OLD_DETAILS.iter().find_map(|name| fs::read(old.join(name)).ok());
    let details: Value = details.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    let demos = OLD_DEMOS.iter().map(|start| numbered(&old, start)).find(|found| !found.is_empty());
    for (pictures, part) in
        [(demos.unwrap_or_default(), layout::DEMO), (numbered(&old, OLD_REFERENCE), layout::REFERENCE)]
    {
        if !pictures.is_empty() {
            write_pictures(&pictures, new, part)?;
        }
    }
    if details["ref"].as_array().is_some_and(|videos| !videos.is_empty()) {
        store::write_json(&new.join(layout::REFERENCE_VIDEOS), &details["ref"])?;
    }
    if let Ok(page) = fs::read(old.join(OLD_PAGE)) {
        store::write(&new.join(layout::EXAMPLE_PAGE), &page)?;
    }
    for text in fs::read_dir(old.join(OLD_TEXTS)).into_iter().flatten().flatten() {
        let text_before = with_todays_names(&fs::read_to_string(text.path())?, &Value::Null);
        store::write(&new.join(layout::OLDER_TEXTS).join(text.file_name()), text_before.as_bytes())?;
    }
    store::write(&new.join(layout::SKILL), with_todays_names(&fs::read_to_string(file)?, &details["needs"]).as_bytes())
}

fn numbered(folder: &Path, start: &str) -> Vec<std::path::PathBuf> {
    (1..=9).map(|n| folder.join(format!("{start}{n}.jpg"))).filter(|picture| picture.is_file()).collect()
}

fn with_todays_names(text: &str, needs: &Value) -> String {
    let text = text.replace('\r', "").replace("\n## Layout\n", "\n## Rules\n");
    let needs = needs.as_array().into_iter().flatten().filter_map(Value::as_str);
    let needs = needs.map(|need| need.replace([';', '\n'], ",")).collect::<Vec<_>>().join("; ");
    if needs.is_empty() { text } else { text.replacen("\n---\n", &format!("\nneeds: {needs}\n---\n"), 1) }
}
