//! What was learned from the changes of a video: lines at the top of a template, and a list of what was kept.

use std::{fs, path::PathBuf, sync::LazyLock};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::{Error, Library, Result, layout, store};

/// How many lines the list keeps.
const HISTORY: usize = 60;
/// Said before the learned lines of a part, in the language of the app.
const FIRST: [&str; 2] = ["These points win over the text below:", "Các điểm này thắng phần viết bên dưới:"];
/// The longest a part of a template may get.
const LONGEST_PART: usize = 4000;

static MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[#-]+ *").unwrap());

/// A line that was kept, and where.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KeptLine {
    /// The video that taught it.
    pub id: String,
    /// Its title.
    pub video: String,
    /// `template`, `project`, `all` or `video`.
    #[serde(rename = "where")]
    pub place: String,
    /// The line.
    pub text: String,
    /// Seconds since 1970.
    #[serde(rename = "t")]
    pub at: f64,
}

/// A template that got lines, with what is needed to take them back.
#[derive(Debug, Clone, PartialEq)]
pub struct TaughtTemplate {
    /// Its slug.
    pub slug: String,
    /// Its name.
    pub name: String,
    /// Whether it is a new copy of a built-in one.
    pub is_copy: bool,
    /// File with the text it had before.
    pub before: Option<String>,
}

impl Library {
    fn lessons_file(&self) -> PathBuf {
        self.user.join(layout::LESSONS)
    }

    /// Every line that was kept, oldest first. Without a readable list it starts anew.
    pub fn kept_lines(&self) -> Vec<KeptLine> {
        store::read_or_default(&self.lessons_file()).unwrap_or_default()
    }

    /// Replaces the list.
    pub fn write_kept_lines(&self, lines: &[KeptLine]) -> Result<()> {
        store::write_json(&self.lessons_file(), &&lines[lines.len().saturating_sub(HISTORY)..])
    }

    /// Puts lines at the top of the look and of the story of a template. A built-in template is copied first.
    pub fn teach_template(
        &self,
        slug: &str,
        look: &[String],
        story: &[String],
        in_english: bool,
    ) -> Result<TaughtTemplate> {
        let template = self.template(slug)?.ok_or(Error::NoSuchTemplate)?;
        let is_copy = !template.own;
        let slug = if is_copy { self.copy_template(slug, in_english)? } else { slug.to_owned() };
        let file = self.own_folder(&slug).join(layout::SKILL);
        let old = fs::read_to_string(&file)?.replace('\r', "");
        let first = FIRST[usize::from(!in_english)];
        let new = add_lines(&old, "Look", look, first).and_then(|text| add_lines(&text, "Story", story, first));
        let Some(new) = new else {
            if is_copy {
                self.remove_template(&slug)?;
            }
            return Err(Error::TemplateTooLong);
        };
        let _turn = self.write_turn();
        let mut before = None;
        if !is_copy {
            let name = format!("{:.0}.md", store::now() * 1e6);
            store::write(&self.own_folder(&slug).join(layout::OLDER_TEXTS).join(&name), old.as_bytes())?;
            before = Some(name);
        }
        store::write(&file, new.as_bytes())?;
        let name = self.template(&slug)?.map(|template| template.name).unwrap_or_default();
        Ok(TaughtTemplate { slug, name, is_copy, before })
    }

    /// Takes the lines back.
    pub fn untaught_template(&self, taught: &TaughtTemplate) -> Result<()> {
        let file = self.own_folder(&taught.slug).join(layout::SKILL);
        if !file.is_file() {
            return Ok(());
        }
        if taught.is_copy {
            return self.remove_template(&taught.slug);
        }
        let plain = taught.before.as_deref().filter(|name| !name.contains(['/', '\\']));
        let before = plain.map(|name| self.own_folder(&taught.slug).join(layout::OLDER_TEXTS).join(name));
        if let Some(before) = before.filter(|before| before.is_file()) {
            let _turn = self.write_turn();
            store::write(&file, &fs::read(before)?)?;
        }
        Ok(())
    }
}

/// The text with lines at the top of one part. `None`: the part would be too long.
fn add_lines(text: &str, part: &str, lines: &[String], first: &str) -> Option<String> {
    if lines.is_empty() {
        return Some(text.to_owned());
    }
    let lines: String = lines.iter().map(|line| format!("- {}\n", MARKS.replace(line, ""))).collect();
    let heading = Regex::new(&format!(r"(?m)^## +{part} *\n")).ok()?;
    let Some(heading) = heading.find(text) else {
        return Some(format!("{}\n## {part}\n{lines}", text.trim_end_matches('\n')));
    };
    let (before, rest) = text.split_at(heading.end());
    // lines from an earlier video stay below the new ones
    let known = FIRST.iter().find(|first| rest.starts_with(**first));
    let rest = known.map_or(rest, |known| rest[known.len()..].trim_start_matches('\n'));
    let new = format!("{}\n{lines}{rest}", known.unwrap_or(&first));
    let end = new.find("\n## ").unwrap_or(new.len());
    (new[..end].chars().count() <= LONGEST_PART).then(|| format!("{before}{new}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = "---\nname: Mine\ndescription: d\n---\n## Look\nFlat shapes.\n## Story\nSlow.\n";

    fn library() -> (tempfile::TempDir, Library) {
        let folder = tempfile::tempdir().unwrap();
        let (built_in, user) = (folder.path().join("built-in"), folder.path().join("user"));
        for (folder, text) in [
            (built_in.join("shipped"), TEMPLATE.replace("Mine", "Shipped")),
            (user.join("skills/mine"), TEMPLATE.into()),
        ] {
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("SKILL.md"), text).unwrap();
        }
        (folder, Library::new(built_in, user))
    }

    #[test]
    fn lines_go_to_the_top_of_their_part_and_can_be_taken_back() {
        let (_folder, library) = library();
        let look = |line: &str| [line.to_owned()];
        let first = library.teach_template("mine", &look("# Bigger type"), &[], true).unwrap();
        library.teach_template("mine", &look("No red"), &look("Start with a question"), false).unwrap();
        let mine = library.template("mine").unwrap().unwrap();
        assert_eq!(mine.look, "These points win over the text below:\n- No red\n- Bigger type\nFlat shapes.");
        assert!(mine.story.ends_with("- Start with a question\nSlow."));
        library.untaught_template(&first).unwrap();
        assert_eq!(library.template("mine").unwrap().unwrap().look, "Flat shapes.");
    }

    #[test]
    fn a_built_in_template_is_copied_first() {
        let (_folder, library) = library();
        let taught = library.teach_template("shipped", &["Thin lines".into()], &[], true).unwrap();
        assert!(taught.is_copy);
        assert_eq!(library.template("shipped").unwrap().unwrap().look, "Flat shapes.");
        assert!(library.template(&taught.slug).unwrap().unwrap().look.contains("Thin lines"));
        library.untaught_template(&taught).unwrap();
        assert!(library.template(&taught.slug).unwrap().is_none());
    }

    #[test]
    fn a_part_cannot_grow_without_end() {
        let (_folder, library) = library();
        let long = ["word ".repeat(900)];
        assert!(matches!(library.teach_template("shipped", &long, &[], true), Err(Error::TemplateTooLong)));
        assert_eq!(library.templates().unwrap().iter().filter(|template| template.own).count(), 1);
    }

    #[test]
    fn a_missing_part_is_added() {
        let text = add_lines("---\nname: a\n---\n## Look\nx\n", "Story", &["Short".into()], FIRST[0]).unwrap();
        assert!(text.ends_with("x\n## Story\n- Short\n"));
    }

    #[test]
    fn only_the_latest_lines_stay_in_the_list() {
        let (_folder, library) = library();
        let line = |i: usize| KeptLine {
            id: "v".into(),
            video: "V".into(),
            place: "all".into(),
            text: i.to_string(),
            at: 1.0,
        };
        library.write_kept_lines(&(0..70).map(line).collect::<Vec<_>>()).unwrap();
        let kept = library.kept_lines();
        assert_eq!((kept.len(), kept[0].text.as_str()), (60, "10"));
    }
}
