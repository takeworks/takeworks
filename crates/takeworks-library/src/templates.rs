//! Templates typed with `#` in an idea. The app calls them skills. Each one is a folder with a `SKILL.md`: a short
//! header, then a section for the story, the look, the captions and the rules, all optional.

use std::{
    collections::HashMap,
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::UNIX_EPOCH,
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    Error, Field, Library, Result, fill_in, layout, store,
    text::{free_slug, limit, one_line, slug},
};

pub(crate) const MAX_SECTION_CHARS: usize = 4000;
/// Stands between the things a template asks the user for.
const NEEDS_MARK: &str = ";";

pub(crate) static COLOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#[0-9a-fA-F]{6}\b").unwrap());
static COLOR_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*(?:Main colours|Bảng màu chính): #[0-9a-fA-F]{6}(?:, #[0-9a-fA-F]{6})*\.(?: Use these [^\n]*)?")
        .unwrap()
});
static SECTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## +(.+)$").unwrap());
static HEADING_MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^#+ *").unwrap());

/// The most files of a folder a template can ask for.
const MOST_FILES: usize = 20;

/// A way to tell, draw or caption a video.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Template {
    /// Name of its folder.
    pub slug: String,
    /// Shown to the user and typed after `#`.
    pub name: String,
    /// One line about it.
    pub description: String,
    /// How the story is told.
    pub story: String,
    /// What the pictures look like.
    pub look: String,
    /// What the captions look like.
    pub captions: String,
    /// What holds for the whole video, on top of any style.
    pub rules: String,
    /// Built-in caption style the app draws itself.
    pub kind: String,
    /// Whether the user made it.
    pub own: bool,
    /// Whether it ships with the app, also when the community site has a newer copy of it.
    pub built_in: bool,
    /// Who shared it on the community site. Empty for built-in templates and the user's own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// Its version, as its author counts.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub version: String,
    /// The licence it is shared under.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub license: String,
    /// Name of the video it was saved from.
    pub from_video: String,
    /// 3D pack the look needs.
    pub pack: String,
    /// Clock setting of the story.
    pub clock: String,
    /// How many files of a folder it can use, when that is more than usual.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<usize>,
    /// Story type.
    #[serde(rename = "type")]
    pub story_type: String,
    /// Main colors, as `#RRGGBB`.
    pub palette: Vec<String>,
    /// Addresses of the demo pictures.
    pub pictures: Vec<String>,
    /// Reference videos, needs and frames, when the template has them.
    #[serde(flatten)]
    pub details: Option<Details>,
    /// English name and description, for display, when the template also has them in Vietnamese.
    #[serde(rename = "en", skip_serializing_if = "Option::is_none")]
    pub english: Option<Value>,
    /// Typed inputs of a built-in fill-in skill (`fields.json` paired with `page.html`).
    /// Never populated for community skills or user-added folders.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<Field>>,
}

/// What a template was learned from and what it asks for.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Details {
    /// Reference videos.
    #[serde(rename = "ref")]
    pub references: Vec<Value>,
    /// What the user should bring.
    pub needs: Vec<String>,
    /// Addresses of the reference frames.
    pub ref_frames: Vec<String>,
}

/// A new template, or a change to one of the user's own when `slug` is set.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[allow(missing_docs, reason = "same fields as Template")]
pub struct TemplateEdit {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub story: String,
    pub look: String,
    pub captions: String,
    /// `None` leaves them alone.
    pub rules: Option<String>,
    /// Colours as (old, new); the old one is empty for an added colour. `None` leaves them alone.
    pub colours: Option<Vec<(String, String)>>,
}

impl Library {
    /// Every template, built-in ones first. A community template replaces a built-in one with the same slug, and the
    /// user's own file replaces both.
    pub fn templates(&self) -> Result<Vec<Template>> {
        let mut found: Vec<Template> = Vec::new();
        let sources = [
            Some((self.built_in.clone(), false, true)),
            self.community.as_ref().map(|folder| (folder.clone(), false, false)),
            Some((self.user.join(layout::SKILLS), true, false)),
        ];
        for (folder, own, is_built_in) in sources.into_iter().flatten() {
            for path in files_in(&folder) {
                let Some(mut template) = read(&path, own, is_built_in)? else { continue };
                if !own {
                    template.slug = layout::todays_slug(&template.slug).to_owned();
                }
                match found.iter_mut().find(|t| t.slug == template.slug) {
                    // a skill with its own page only works as it ships, nobody can replace it from the site
                    Some(old) if !own && old.fields.is_some() => {}
                    Some(old) => {
                        template.built_in = !own && old.built_in;
                        // the site does not carry the videos a built-in template was learned from
                        if let (false, Some(new), Some(old)) = (own, &mut template.details, &old.details)
                            && new.references.is_empty()
                        {
                            new.references.clone_from(&old.references);
                        }
                        *old = template;
                    }
                    None => found.push(template),
                }
            }
        }
        Ok(found)
    }

    /// The template with this slug.
    pub fn template(&self, slug: &str) -> Result<Option<Template>> {
        let slug = layout::todays_slug(slug);
        Ok(self.templates()?.into_iter().find(|t| t.slug == slug))
    }

    /// Creates a template or changes one of the user's own, and returns its slug.
    pub fn save_template(&self, edit: &TemplateEdit) -> Result<String> {
        let _turn = self.write_turn();
        let all = self.templates()?;
        let name = limit(edit.name.trim(), 40);
        let named = slug(&name);
        if named.is_empty() {
            return Err(Error::TemplateNeedsName);
        }
        if all.iter().any(|t| t.slug != edit.slug && (t.slug == named || slug(&t.name) == named)) {
            return Err(Error::TemplateNameTaken);
        }
        let old = all.iter().find(|t| t.slug == edit.slug);
        if !edit.slug.is_empty() && !old.is_some_and(|t| t.own) {
            return Err(Error::BuiltInTemplate);
        }
        let mut new = old.cloned().unwrap_or_default();
        if new.slug.is_empty() {
            new.slug = free_slug(&name, 32, |s| all.iter().any(|t| t.slug == s));
        }
        new.name = name;
        new.description = limit(edit.description.trim(), 120);
        new.story = section(&edit.story);
        new.look = section(&edit.look);
        new.captions = section(&edit.captions);
        if let Some(rules) = &edit.rules {
            new.rules = section(rules);
        }
        if let Some(colours) = &edit.colours {
            let colours = checked_colors(colours);
            new.look = color_look(&new.look, &colours);
            new.palette = distinct(&colours);
            let page = self.own_folder(&new.slug).join(layout::EXAMPLE_PAGE);
            if page.is_file() {
                store::write(&page, recolor(&fs::read_to_string(&page)?, &colours).as_bytes())?;
            }
        }
        // edited captions no longer match the style the app draws by itself
        if !old.is_some_and(|t| t.captions.split_whitespace().eq(new.captions.split_whitespace())) {
            new.kind.clear();
        }
        if [&new.story, &new.look, &new.captions, &new.rules].iter().all(|part| part.is_empty()) {
            return Err(Error::EmptyTemplate);
        }
        self.write_template(&new)?;
        Ok(new.slug)
    }

    /// Copies a built-in template into the user's own, so it can be edited, and returns the new slug.
    pub fn copy_template(&self, slug_to_copy: &str, in_english: bool) -> Result<String> {
        let _turn = self.write_turn();
        let all = self.templates()?;
        let source = all.iter().find(|t| t.slug == slug_to_copy && !t.own).ok_or(Error::NoSuchTemplate)?;
        let mut copy = source.clone();
        if let Some(english) = copy.english.take().filter(|_| in_english) {
            let fields = [("name", &mut copy.name), ("description", &mut copy.description)];
            for (key, field) in fields {
                if let Some(text) = english[key].as_str() {
                    *field = text.to_owned();
                }
            }
        }
        let base = limit(&copy.name, 32);
        let taken = |name: &str| all.iter().any(|t| t.slug == slug(name));
        copy.name = (2..).map(|n| format!("{base} {n}")).find(|name| !taken(name)).unwrap_or(base);
        copy.slug = limit(&slug(&copy.name), 36).trim_matches('-').to_owned();

        copy.author.clear();
        let target = self.own_folder(&copy.slug);
        let origin = self.shared_folder(slug_to_copy);
        copy_demo_pictures(&origin, &target)?;
        let page = self.built_in.join(slug_to_copy).join(layout::EXAMPLE_PAGE);
        if page.is_file() {
            store::write(&target.join(layout::EXAMPLE_PAGE), &fs::read(page)?)?;
        }
        let videos = origin.join(layout::REFERENCE_VIDEOS);
        if videos.is_file() {
            store::write(&target.join(layout::REFERENCE_VIDEOS), &fs::read(videos)?)?;
        }
        self.write_template(&copy)?;
        Ok(copy.slug)
    }

    /// Moves one of the user's templates out of the way. It stays on disk, so it can be brought back by hand.
    pub fn remove_template(&self, slug: &str) -> Result<()> {
        let _turn = self.write_turn();
        if !self.template(slug)?.is_some_and(|t| t.own) {
            return Err(Error::NotYourTemplate);
        }
        let bin = self.user.join(layout::SKILLS).join(layout::REMOVED);
        fs::create_dir_all(&bin)?;
        Ok(fs::rename(self.own_folder(slug), bin.join(format!("{slug}-{:.0}", store::now())))?)
    }

    /// The folder of one of the user's templates.
    pub(crate) fn own_folder(&self, slug: &str) -> PathBuf {
        self.user.join(layout::SKILLS).join(slug)
    }

    /// The folder of a template that is not the user's own.
    pub(crate) fn shared_folder(&self, slug: &str) -> PathBuf {
        let slugs = || std::iter::once(slug).chain(layout::older_slug(slug));
        let folders = [self.community.as_ref(), Some(&self.built_in)].into_iter().flatten();
        let mut places = folders.flat_map(|folder| slugs().map(|slug| folder.join(slug)));
        places.find(|place| place.join(layout::SKILL).is_file()).unwrap_or_else(|| self.built_in.join(slug))
    }

    pub(crate) fn write_template(&self, t: &Template) -> Result<()> {
        write_to(&self.user.join(layout::SKILLS), t)
    }
}

/// Writes what a template says into its own folder in `folder`.
pub(crate) fn write_to(folder: &Path, t: &Template) -> Result<()> {
    let palette = t.palette.join(" ");
    let needs = t.details.iter().flat_map(|d| &d.needs).map(|need| need.replace(NEEDS_MARK, ","));
    let needs: Vec<String> = needs.filter(|need| !need.trim().is_empty()).collect();
    // settings of a part go away together with the part
    let with = |part: &str, value: &str| if part.is_empty() { String::new() } else { value.to_owned() };
    let header = [
        ("version", t.version.clone()),
        ("author", t.author.clone()),
        ("license", t.license.clone()),
        ("from_video", t.from_video.clone()),
        ("palette", palette),
        ("pack", with(&t.look, &t.pack)),
        ("clock", with(&t.story, &t.clock)),
        ("files", t.files.map(|files| files.to_string()).unwrap_or_default()),
        ("type", with(&t.story, &t.story_type)),
        ("kind", with(&t.captions, &t.kind)),
        ("needs", needs.join(&format!("{NEEDS_MARK} "))),
    ];
    let line = |text: &str| one_line(text, usize::MAX);
    let mut out = "---\n".to_owned();
    for (key, text) in [("name", &t.name), ("description", &t.description)] {
        match t.english.as_ref().and_then(|english| english[key].as_str()) {
            Some(english) => out += &format!("{key}: {}\n{key}_vi: {}\n", line(english), line(text)),
            None => out += &format!("{key}: {}\n", line(text)),
        }
    }
    for (key, value) in header.iter().filter(|(_, value)| !value.is_empty()) {
        out += &format!("{key}: {}\n", line(value));
    }
    out += "---\n";
    for (title, text) in [("Story", &t.story), ("Look", &t.look), ("Captions", &t.captions), ("Rules", &t.rules)] {
        if !text.is_empty() {
            out += &format!("## {title}\n{text}\n");
        }
    }
    store::write(&folder.join(&t.slug).join(layout::SKILL), out.as_bytes())
}

/// Text for one section. Heading marks would start a new section, so they go.
pub(crate) fn section(text: &str) -> String {
    HEADING_MARK.replace_all(&limit(text.trim(), MAX_SECTION_CHARS), "").trim().to_owned()
}

/// What is in `folder`, sorted.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder).into_iter().flatten().flatten().map(|f| f.path()).collect();
    paths.sort();
    paths
}

/// The pictures in one part of a template's folder, in order.
pub(crate) fn pictures(folder: &Path, part: &str) -> Vec<PathBuf> {
    let mut found = files_in(&folder.join(part));
    found.retain(|path| layout::is_template_picture(part, &path.file_name().unwrap_or_default().to_string_lossy()));
    found
}

/// Copies the demo pictures of a template.
pub(crate) fn copy_demo_pictures(from: &Path, to: &Path) -> Result<()> {
    write_pictures(&pictures(from, layout::DEMO), to, layout::DEMO)
}

/// Copies pictures into one part of a template's folder, under the names they have there.
pub(crate) fn write_pictures(pictures: &[impl AsRef<Path>], folder: &Path, part: &str) -> Result<()> {
    fs::create_dir_all(folder.join(part))?;
    for (i, picture) in pictures.iter().enumerate() {
        fs::copy(picture, folder.join(part).join(format!("{}.jpg", i + 1)))?;
    }
    Ok(())
}

/// `None` when the folder is not a template: odd name, no `SKILL.md`, no header or no content.
fn read(folder: &Path, own: bool, is_built_in: bool) -> Result<Option<Template>> {
    read_as_source(folder, folder.file_name().unwrap_or_default().to_string_lossy().into_owned(), own, is_built_in)
}

/// The same for a folder whose name is not a slug. Never loads a fill-in page.
pub(crate) fn read_as(folder: &Path, slug: String, own: bool) -> Result<Option<Template>> {
    read_as_source(folder, slug, own, false)
}

fn read_as_source(folder: &Path, slug: String, own: bool, is_built_in: bool) -> Result<Option<Template>> {
    let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if slug.is_empty() || slug.len() > 40 || !slug.chars().all(valid) {
        return Ok(None);
    }
    let text = match fs::read_to_string(folder.join(layout::SKILL)) {
        Ok(text) => text.replace('\r', ""),
        // a folder without the file, or a file next to the folders
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let Some((header, body)) = text.strip_prefix("---\n").and_then(|t| t.split_once("\n---\n")) else {
        return Ok(None);
    };
    let header: HashMap<&str, &str> =
        header.lines().filter_map(|l| l.split_once(':')).map(|(key, value)| (key, value.trim())).collect();
    let sections = sections(body);
    let field = |key: &str| header.get(key).copied().unwrap_or_default().to_owned();
    let part = |key: &str| sections.get(key).cloned().unwrap_or_default();

    let mut name = Some(field("name")).filter(|n| !n.is_empty()).unwrap_or_else(|| slug.clone());
    let mut description = field("description");
    let mut english = None;
    if !field("name_vi").is_empty() {
        english = Some(json!({"name": name, "description": description}));
        name = field("name_vi");
        description = field("description_vi");
    }
    let template = Template {
        name: limit(&name, 40),
        description: limit(&description, 120),
        story: part("story"),
        look: part("look"),
        captions: part("captions"),
        rules: part("rules"),
        kind: field("kind"),
        own,
        built_in: is_built_in,
        author: if own { String::new() } else { limit(&field("author"), 40) },
        version: limit(&field("version"), 24),
        license: limit(&field("license"), 60),
        from_video: field("from_video"),
        pack: field("pack"),
        clock: field("clock"),
        files: field("files").parse().ok().filter(|files| (1..=MOST_FILES).contains(files)),
        story_type: field("type"),
        palette: COLOR.find_iter(&field("palette")).map(|m| m.as_str().to_owned()).collect(),
        pictures: picture_urls(folder, layout::DEMO, &slug),
        details: details(folder, &slug, &field("needs")),
        english,
        fields: if is_built_in { fill_in::read_built_in_fields(folder)? } else { None },
        slug,
    };
    let empty = template.fields.is_none()
        && [&template.story, &template.look, &template.captions, &template.rules].iter().all(|t| t.is_empty());
    Ok((!empty).then_some(template))
}

pub(crate) fn checked_colors(colors: &[(String, String)]) -> Vec<(String, String)> {
    let color = |text: &str| COLOR.find(text).filter(|m| m.as_str() == text).map(|m| m.as_str().to_uppercase());
    colors.iter().filter_map(|(old, new)| Some((color(old).unwrap_or_default(), color(new)?))).take(10).collect()
}

pub(crate) fn distinct(colors: &[(String, String)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for (_, new) in colors {
        if !out.contains(new) {
            out.push(new.clone());
        }
    }
    out
}

/// Replaces every changed color at once, so swapping two colors works.
pub(crate) fn recolor(text: &str, colors: &[(String, String)]) -> String {
    COLOR
        .replace_all(text, |found: &regex::Captures| {
            let old = found[0].to_uppercase();
            let new = colors.iter().rev().find(|(from, to)| *from == old && from != to);
            new.map_or_else(|| found[0].to_owned(), |(_, to)| to.clone())
        })
        .into_owned()
}

/// The look without the line that names its main colours. The user picks those apart from the text.
pub fn without_color_line(look: &str) -> String {
    COLOR_LINE.replace_all(look, "").into_owned()
}

/// The look with its line of main colors rewritten.
pub(crate) fn color_look(look: &str, colors: &[(String, String)]) -> String {
    let look = recolor(&without_color_line(look), colors).trim_end().to_owned();
    if colors.is_empty() {
        return look;
    }
    let gap = if look.is_empty() { "" } else { "\n" };
    let list = distinct(colors).join(", ");
    format!("{look}{gap}Main colours: {list}. Use these instead of any other colours in the reference page.")
}

/// Section text by lowercase title.
fn sections(body: &str) -> HashMap<String, String> {
    let titles: Vec<_> = SECTION.captures_iter(body).collect();
    let mut out = HashMap::new();
    for (i, title) in titles.iter().enumerate() {
        let end = titles.get(i + 1).map_or(body.len(), |next| next.get_match().start());
        let text = body[title.get_match().end()..end].trim();
        out.insert(title[1].trim().to_lowercase(), limit(text, MAX_SECTION_CHARS));
    }
    out
}

/// Picture addresses. The time of the last change is part of it, so a new picture is never hidden by a cache.
fn picture_urls(folder: &Path, part: &str, slug: &str) -> Vec<String> {
    let url = |path: PathBuf| {
        let changed = fs::metadata(&path).ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
        let name = path.file_name()?.to_string_lossy();
        Some(format!("{}/{slug}/{part}/{name}?{changed}", layout::PICTURE_URL))
    };
    pictures(folder, part).into_iter().filter_map(url).collect()
}

fn details(folder: &Path, slug: &str, needs: &str) -> Option<Details> {
    let videos = fs::read(folder.join(layout::REFERENCE_VIDEOS)).ok();
    let videos: Option<Vec<Value>> = videos.and_then(|text| serde_json::from_slice(&text).ok());
    if needs.is_empty() && videos.is_none() {
        return None;
    }
    let needs = needs.split(NEEDS_MARK).map(str::trim).filter(|need| !need.is_empty());
    Some(Details {
        references: videos.into_iter().flatten().filter(Value::is_object).take(3).collect(),
        needs: needs.take(4).map(str::to_owned).collect(),
        ref_frames: picture_urls(folder, layout::REFERENCE, slug),
    })
}
