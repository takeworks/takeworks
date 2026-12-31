//! Names of the files and folders on disk, in one place.
//!
//! `takeworks-pipeline/src/new_names.rs` brings the folders of older versions over.

pub(crate) const PROJECTS: &str = "projects.json";
pub(crate) const STYLE: &str = "style.json";
pub(crate) const MUSIC: &str = "music";
/// The user's templates, one folder each. People know them as skills.
pub(crate) const SKILLS: &str = "skills";
/// What a template says: a short header, then a section for every part it has.
pub(crate) const SKILL: &str = "SKILL.md";
/// Pictures of what it makes: `1.jpg`, `2.jpg`.
pub(crate) const DEMO: &str = "demo";
/// Frames of the videos it was learned from, and the list of those videos.
pub(crate) const REFERENCE: &str = "reference";
pub(crate) const REFERENCE_VIDEOS: &str = "reference/videos.json";
/// The finished page it was saved from.
pub(crate) const EXAMPLE_PAGE: &str = "examples/page.html";
/// Input schema of a built-in fill-in skill.
pub(crate) const FIELDS: &str = "fields.json";
/// Fixed HTML page carried by a built-in fill-in skill.
pub(crate) const FILL_PAGE: &str = "page.html";
/// Removed templates, inside the folder of the others.
pub(crate) const REMOVED: &str = ".removed";
/// Where the web server exposes template pictures.
pub(crate) const PICTURE_URL: &str = "/skills";
pub(crate) const FOOTAGE: &str = "footage";
/// Folders of jobs that are at work.
pub(crate) const WORK: &str = ".work";
/// What the app knows about the community templates it has: the address tag and a version for each.
pub(crate) const COMMUNITY: &str = "community.json";
/// What was kept from the changes of videos.
pub(crate) const LESSONS: &str = "lessons.json";
/// Texts of a template from before it learned something.
pub(crate) const OLDER_TEXTS: &str = ".before";

/// Built-in templates that had another slug, as (old, new). Videos, projects, sentences people type and the community
/// site still use the old ones.
const RENAMED_TEMPLATES: [(&str, &str); 7] = [
    ("ba-y", "three-ideas"),
    ("cat-giay", "paper-cut"),
    ("dong-luc", "motivation"),
    ("ho-so", "case-file"),
    ("lam-tuong", "myth-buster"),
    ("mot-net", "one-line"),
    ("phan-bang", "chalkboard"),
];

/// The slug a template has today.
pub fn todays_slug(slug: &str) -> &str {
    RENAMED_TEMPLATES.iter().find(|(old, _)| *old == slug).map_or(slug, |(_, new)| new)
}

/// The slug a template had before, if it was renamed.
pub(crate) fn older_slug(slug: &str) -> Option<&'static str> {
    RENAMED_TEMPLATES.iter().find(|(_, new)| *new == slug).map(|(old, _)| *old)
}

/// Whether this is a picture in the folder of a template: `demo/1.jpg` or `reference/1.jpg`.
pub fn is_template_picture(folder: &str, name: &str) -> bool {
    let number = name.strip_suffix(".jpg").map(str::as_bytes);
    [DEMO, REFERENCE].contains(&folder) && matches!(number, Some([b'0'..=b'9']))
}
