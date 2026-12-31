//! Compares what the crates below the pipeline answer with recorded answers. Most come from the first version of
//! TakeWorks, written in Python. Each case names a function and gives its input as JSON; the modules here call the real
//! function.

mod library;
mod page;
mod prompts;
mod text;

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use takeworks_library::{Library, TemplateChoice, VideoLook};
use takeworks_pipeline::what_a_video_shows;
use takeworks_prompts::Studio;
use takeworks_video::{Language, Videos};

type Error = Box<dyn std::error::Error>;
type Reply = Result<Value, Error>;

/// One call: what it was given, and what it may need.
struct Call<'a> {
    library: &'a Library,
    videos: &'a Videos,
    /// The folder of the user's library.
    kept: &'a Path,
    /// Fonts and scripts that ship with the app.
    assets: &'a Path,
    input: Value,
}

/// Fields any call may carry.
#[derive(Deserialize)]
struct Common {
    #[serde(default)]
    app_language: Language,
    #[serde(default)]
    photo_program: PathBuf,
}

impl Call<'_> {
    fn read<T: DeserializeOwned>(&self) -> Result<T, Error> {
        Ok(T::deserialize(&self.input)?)
    }

    fn studio(&self) -> Result<Studio<'_>, Error> {
        let Common { app_language, photo_program } = self.read()?;
        Ok(Studio {
            library: self.library,
            templates: self.library.templates()?,
            videos: self.videos,
            language: app_language,
            photo_program,
        })
    }

    fn answer(&self, name: &str) -> Reply {
        text::call(name, self)
            .or_else(|| library::call(name, self))
            .or_else(|| page::call(name, self))
            .or_else(|| prompts::call(name, self))
            .unwrap_or_else(|| Err(format!("no function {name}").into()))
    }
}

fn reply(value: impl Serialize) -> Reply {
    Ok(serde_json::to_value(value)?)
}

const FIXTURES: &str = "tests/recorded/fixtures";

#[derive(Deserialize)]
struct Case {
    call: String,
    input: Value,
    #[serde(default)]
    expected: Value,
    /// Set when the call has to fail, with what it says.
    error: Option<String>,
    /// Files of the user's library during this call.
    #[serde(default)]
    library: BTreeMap<String, Value>,
    /// Files the call has to write: the template, and its text files with the number of pictures.
    saved: Option<(String, BTreeMap<String, Value>)>,
    /// Files the call has to copy.
    files: Option<Vec<String>>,
    /// What the changes of [`takeworks_page::looks`] have to make of the narration.
    narration: Option<Value>,
    /// Uses the folders of the case before it.
    #[serde(default)]
    after: bool,
}

/// Values that many cases use are stored once.
#[derive(Deserialize)]
struct Fixtures {
    shared: Vec<Value>,
    cases: Vec<Case>,
}

impl Fixtures {
    fn read() -> Vec<Case> {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(FIXTURES).join("cases.json");
        let Self { shared, mut cases } = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
        let fill = |value: &mut Value| {
            if let Some(place) = value.get("shared").and_then(Value::as_u64) {
                *value = shared[usize::try_from(place).unwrap()].clone();
            }
        };
        for case in &mut cases {
            case.input.as_object_mut().unwrap().values_mut().for_each(fill);
            fill(&mut case.expected);
        }
        cases
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target)
        } else {
            fs::copy(entry.path(), target).map(drop).unwrap()
        }
    }
}

struct Folders {
    root: tempfile::TempDir,
    library: Library,
}

impl Folders {
    fn new() -> Self {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = tempfile::tempdir().unwrap();
        let (videos, library) = (root.path().join("videos"), root.path().join("library"));
        copy(&here.join(FIXTURES).join("videos"), &videos);
        copy(&here.join(FIXTURES).join("library"), &library);
        fs::create_dir(root.path().join("work")).unwrap();
        let built_in = here.join("../../skills");
        let library = Library::new(built_in, library);
        library.move_older_skills().unwrap();
        Self { library, root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn call(&self, name: &str, input: Value) -> Reply {
        let (videos, kept) = (Videos::new(self.path("videos")), self.path("library"));
        let assets = &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        Call { library: &self.library, videos: &videos, kept: &kept, assets, input }.answer(name)
    }

    fn shown(&self, input: &Value) -> VideoLook {
        let video = serde_json::from_value(input["video"].clone()).unwrap();
        what_a_video_shows(&Videos::new(self.path("videos")), &video)
    }

    /// Python saved under a slug that did not exist yet. Here it has to, so a small template goes first.
    fn save_as_template(&self, input: &Value) -> Result<Value, String> {
        let text = |key: &str| input[key].as_str().unwrap().to_owned();
        let folder = self.path("library/skills").join(text("slug"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("SKILL.md"), "---\nname: x\n---\n## Story\nx\n").unwrap();
        let pair = |pair: &Value| Some((pair[0].as_str()?.to_owned(), pair[1].as_str()?.to_owned()));
        let choice = TemplateChoice {
            slug: text("slug"),
            name: text("name"),
            description: text("description"),
            look: text("look"),
            story: text("story"),
            colours: input["colours"].as_array().map(|pairs| pairs.iter().filter_map(pair).collect()),
            keep_look: input["keep_look"] == true,
            keep_story: input["keep_story"] == true,
            cover: usize::try_from(input["cover"].as_u64().unwrap()).unwrap(),
        };
        self.library.save_video_as_template(&self.shown(input), &choice).map(|_| Value::Null).map_err(|e| e.to_string())
    }
}

/// `15` and `15.0` are the same number to everything that reads these files.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        (Value::String(a), Value::String(b)) => undated(a) == undated(b),
        _ => a == b,
    }
}

/// The address of a demo picture without the date of its file, which is different in every copy of the source.
fn undated(text: &str) -> &str {
    match text.rsplit_once(".jpg?") {
        Some((picture, date)) if text.starts_with("/skills/") && date.parse::<u64>().is_ok() => picture,
        _ => text,
    }
}

/// The first place where two texts part.
fn difference(ours: &Value, theirs: &Value) -> String {
    let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned).chars().collect::<Vec<_>>();
    let (ours, theirs) = (text(ours), text(theirs));
    let at = ours.iter().zip(&theirs).take_while(|(a, b)| a == b).count().saturating_sub(60);
    let part = |t: &[char]| t.iter().skip(at).take(260).collect::<String>();
    format!("  rust:   …{}\n  python: …{}", part(&ours), part(&theirs))
}

fn check(case: &Case, folders: &Folders) -> Result<(), String> {
    let mut input = case.input.clone();
    for (field, folder) in [("fonts_to", "fonts"), ("folder", "work")] {
        if input.get(field).is_some() {
            input[field] = json!(folders.path(folder));
        }
    }
    for (name, content) in &case.library {
        fs::write(folders.path("library").join(name), content.to_string()).unwrap();
    }
    let answer = match case.call.as_str() {
        "template_draft" => Ok(json!(folders.shown(&input).draft())),
        "save_video_as_template" => folders.save_as_template(&input),
        call => folders.call(call, input).map_err(|e| e.to_string()),
    };
    if let Some(expected) = &case.error {
        return match answer {
            Err(e) if e == *expected => Ok(()),
            other => Err(format!("  should fail with {expected:?}, got {other:?}")),
        };
    }
    let mut answer = answer.map_err(|e| format!("  failed: {e}"))?;
    // built-in templates that are newer than the recording
    if case.call == "templates"
        && let (Some(ours), Some(recorded)) = (answer.as_object_mut(), case.expected.as_object())
    {
        ours.retain(|slug, _| recorded.contains_key(slug));
        // says where a skill comes from, which is also newer
        for template in ours.values_mut().filter_map(Value::as_object_mut) {
            template.remove("built_in");
        }
    }
    if case.call == "template_page"
        && let Some(page) = answer.as_str()
    {
        let page = Path::new(page).strip_prefix(folders.path("library")).unwrap().to_string_lossy().replace('\\', "/");
        answer = json!(format!("LIBRARY/{page}"));
    }
    if let Some(expected) = &case.narration {
        return check_narration(case, &answer, expected);
    }
    if !same(&answer, &case.expected) {
        return Err(difference(&answer, &case.expected));
    }
    if let Some((slug, files)) = &case.saved {
        let library = folders.path("library");
        for (name, expected) in files.iter().filter(|(name, _)| *name != "pictures") {
            let found = json!(fs::read_to_string(library.join(name)).unwrap_or_default());
            if found != *expected {
                return Err(format!("{name}\n{}", difference(&found, expected)));
            }
        }
        let pictures = fs::read_dir(library.join("skills").join(slug).join("demo")).into_iter().flatten().flatten();
        let pictures = pictures.filter(|f| f.path().extension().is_some_and(|end| end == "jpg")).count();
        if json!(pictures) != files["pictures"] {
            return Err(format!("  {pictures} pictures, not {}", files["pictures"]));
        }
    }
    if let Some(files) = &case.files {
        let found = fs::read_dir(folders.path("work")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap());
        let mut found: Vec<String> = found.collect();
        found.sort();
        if found != *files {
            return Err(format!("  copied {found:?}, not {files:?}"));
        }
    }
    Ok(())
}

/// Python changed the narration itself, here the caller applies the changes.
fn check_narration(case: &Case, answer: &Value, expected: &Value) -> Result<(), String> {
    let narration = &case.input["video"]["narration"];
    let mut titles: Vec<Value> =
        narration["scenes"].as_array().unwrap().iter().map(|scene| scene["subheading"].clone()).collect();
    let mut shown = narration["key_shown"].clone();
    for change in answer["changes"].as_array().unwrap() {
        if let Some(scene) = change["scene"].as_u64() {
            titles[usize::try_from(scene).unwrap()] = change["text"].clone();
        } else {
            shown[change["word"].as_str().unwrap()] = change["text"].clone();
        }
    }
    let ours = json!({"titles": titles, "key_shown": shown});
    if same(&ours, expected) { Ok(()) } else { Err(difference(&ours, expected)) }
}

#[test]
fn answers_as_recorded() {
    let cases = Fixtures::read();
    let mut folders = Folders::new();
    let mut failed: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut is_dirty = false;
    for (i, case) in cases.iter().enumerate() {
        if is_dirty && !case.after {
            folders = Folders::new();
        }
        if let Err(why) = check(case, &folders) {
            failed.entry(&case.call).or_default().push(format!("case {i}\n{why}"));
        }
        is_dirty = case.saved.is_some() || !case.library.is_empty() || case.call == "style_answer";
    }
    let report: Vec<String> =
        failed.iter().map(|(call, whys)| format!("{call}: {} failed, first {}", whys.len(), whys[0])).collect();
    assert!(report.is_empty(), "{} cases\n{}", cases.len(), report.join("\n"));
}
