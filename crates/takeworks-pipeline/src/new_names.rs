//! Brings what older versions wrote over to today's names, once: videos, the library, settings and voices.
//!
//! Until December 2026 most files, and the marks the app puts into a page, had Vietnamese names. This file is the only
//! one that knows them. It may go after December 2027, together with the paintings of old pages in `paintings.js`.
//!
//! A video is done in this order: write down what will be done (`names.json`), rename, rewrite the texts that say
//! the names, and at the very end mark `app.json`. A start that was cut short is taken up at the next one.
//! Nothing is ever written over: what has a new name already is put aside under a name that is free.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime},
};

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha1::{Digest, Sha1};
use takeworks_video::NAMES;

/// What will be done to a video, or was half done.
const JOURNAL: &str = "names.json";
/// A video that was worked on this recently may still have an agent that writes in it.
const JUST_NOW: Duration = Duration::from_secs(60);

/// Folder in folder, inner names first, each by its path before anything was renamed.
const FILES: [(&str, &str); 46] = [
    ("soi/soi.json", "soi/check.json"),
    ("soi", "shots"),
    ("nghe.m4a", "listen.m4a"),
    ("nguon.json", "sources.json"),
    ("nhat-ky", "logs"),
    ("phim.json", "plan.json"),
    ("nhac/nhac.json", "nhac/song.json"),
    ("nhac/bai.m4a", "nhac/song.m4a"),
    ("nhac", "music"),
    ("ban", "versions"),
    ("ban-moi", "newer"),
    ("build/tieng-dong.json", "build/effects.json"),
    ("build/nhip.json", "build/beats.json"),
    ("build/mieng.json", "build/pieces.json"),
    ("build/sach.wav", "build/clean.wav"),
    ("build/nghe.wav", "build/heard.wav"),
    ("build/nghe.json", "build/heard.json"),
    ("build/nghe2.txt", "build/heard-again.txt"),
    ("build/tu.json", "build/words.json"),
    ("build/phu-de.json", "build/captions.json"),
    ("web/khung/tranh/tranh.js", "web/khung/tranh/paintings.js"),
    ("web/khung/tranh/loi.js", "web/khung/tranh/narration.js"),
    ("web/khung/tranh/anh", "web/khung/tranh/pictures"),
    ("web/khung/tranh/nen", "web/khung/tranh/grounds"),
    ("web/khung/tranh", "web/khung/paintings"),
    ("web/khung/dia-cau.js", "web/khung/globe.js"),
    ("web/khung/ve-tinh.js", "web/khung/satellite.js"),
    ("web/khung/luong-dat.js", "web/khung/cutaway.js"),
    ("web/khung", "web/kit"),
    ("web/khung-hinh", "web/frames"),
    ("web/anh", "web/pictures"),
    ("web/phim.mp4", "web/footage.mp4"),
    ("web/truoc.html", "web/before.html"),
    ("web/ban-goc.html", "web/original.html"),
    ("web/loi-doc.json", "web/narration.json"),
    ("web/tranh.md", "web/paintings.md"),
    ("web/dia-cau.md", "web/globe.md"),
    ("web/bo-3d.md", "web/cutaway.md"),
    ("web/cong-cu.md", "web/tools.md"),
    ("web/tieng-dong.md", "web/effects.md"),
    // names that go on: the beginning is replaced
    ("ban-thu.*", "recording."),
    ("web/xem-cu-*", "web/see-old-"),
    ("web/xem-tai-lieu-*", "web/see-document-"),
    ("web/xem-*", "web/see-"),
    ("web/phong-cach-*", "web/style-"),
    ("build/goc-*", "build/source-"),
];
/// In every folder `build/goc-*`.
const IN_A_SOURCE: [(&str, &str); 5] = [
    ("goc.mp4", "source.mp4"),
    ("goc.m4a", "source.m4a"),
    ("tieng.wav", "sound.wav"),
    ("nghe.wav", "heard.wav"),
    ("nghe.json", "heard.json"),
];
/// Older voices, each a folder with a number and files like those of a video.
const OLDER_VOICES: (&str, &str) = ("giong-truoc", "older-voices");

/// Voices and the model for hearing, inner names first.
const VOICES: [(&str, &str); 9] = [
    ("anh/mo-hinh", "anh/models"),
    ("anh/may", "anh/python"),
    ("anh/xong", "anh/tested"),
    ("viet/mo-hinh", "viet/models"),
    ("viet/may", "viet/python"),
    ("viet/xong", "viet/tested"),
    ("nghe", "hearing"),
    ("anh", "english"),
    ("viet", "vietnamese"),
];

/// Classes and ids of a page that was cut from footage. The new ones start with `tw-`, so no agent has used them.
const CUT_CLASSES: [(&str, &str); 6] = [
    ("toi", "tw-shade"),
    ("ghi", "tw-source"),
    ("ten", "tw-title"),
    ("bang", "tw-board"),
    ("dong", "tw-line"),
    ("so", "tw-number"),
];
const CUT_IDS: [(&str, &str); 3] = [("hop", "tw-frame"), ("phim", "tw-footage"), ("bang", "tw-board")];
/// Classes the app gives to captions whose words move.
const CAPTION_CLASSES: [(&str, &str); 3] = [("cau", "tw-words"), ("tu", "tw-word"), ("nhan", "tw-longest")];
/// Names that are nobody else's, wherever they stand in a page or a script of ours.
const OURS: [(&str, &str); 7] = [
    (r"\b__xuat\b", "__twExport"),
    (r"\b__quay\b", "__twRecord"),
    (r"\b__cho\b", "__twWait"),
    (r"\b__di\b", "__twShow"),
    (r"\b__kh\b", "__twFrame"),
    (r"\btw-chinh\b", "tw-edits"),
    (r#"(["'])tieng-dong(["'])"#, "${1}sound-effects${2}"),
];

static OURS_IN_PAGES: LazyLock<Vec<(Regex, &str)>> =
    LazyLock::new(|| OURS.iter().map(|(old, new)| (Regex::new(old).unwrap(), *new)).collect());
static PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)(<style[^>]*>)(.*?)(</style>)|(<script[^>]*>)(.*?)(</script>)").unwrap());
static ATTRIBUTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"\b(class|id)=(\\?["']?)([\w -]+)"#).unwrap());
static SELECTOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([.#])([a-z]+)([\w-]?)").unwrap());
/// A whole text or a whole comment of a script, so that what stands between two texts is never taken for one.
static QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?s)"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`(?:[^`\\]|\\.)*`|//[^\n]*|/\*.*?\*/"#).unwrap()
});
static NAMED_IN_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(getElementById\(|classList\.\w+\(|className\s*=\s*)(["'])([a-z]+)(["'])"#).unwrap()
});
static JSON_TEXT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""((?:[^"\\]|\\.)*)"(\s*:)?"#).unwrap());
static VOICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""may:([a-z]{2}_[a-z]+)""#).unwrap());
static EDITED_CLASS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"("l"\s*:\s*")([\w -]+)(")"#).unwrap());
static EDITED_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r##"("p"\s*:\s*\[\s*"#)([a-z]+)(")"##).unwrap());

/// Told to an agent whose conversation began before the names changed.
pub(crate) const TELL_AGENT: &str = "The app gave files and marks in this folder English names since we last talked, and changed the page to match. \
Use only the new ones: khung/ is kit/, khung/tranh/ is kit/paintings/, khung/dia-cau.js is kit/globe.js, khung/luong-dat.js is kit/cutaway.js, \
anh/ is pictures/, phim.mp4 is footage.mp4, truoc.html is before.html, ban-goc.html is original.html, loi-doc.json is narration.json, \
tieng-dong.md is effects.md and the block tieng-dong is sound-effects, tranh.md is paintings.md, dia-cau.md is globe.md, bo-3d.md is cutaway.md, \
cong-cu.md is tools.md, xem-*.jpg are see-*.jpg, phong-cach-*.html are style-*.html, the block tw-chinh is tw-edits. \
In a video cut from footage: #hop is #tw-frame, #phim is #tw-footage, #bang is #tw-board, .toi is .tw-shade, .ghi is .tw-source, .ten is .tw-title, \
.dong is .tw-line, and the script Goc is SourceFilm. Read index.html again before you change it.\n\n";

const STUCK: &str = "The files of this video still have the names of an older version, because one could not be renamed. Nothing is lost. Close other programs that use this video and start TakeWorks again.";
const AT_WORK: &str =
    "This video was still being worked on when TakeWorks started. Start TakeWorks again in a minute to open it.";

/// What will be done to one folder.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Plan {
    /// What has a new name already and makes room, before anything else.
    asides: Vec<(String, String)>,
    /// Paths to rename, in this order.
    moves: Vec<(String, String)>,
    /// Texts to rewrite by their new path, each with the checksum it had. One with another checksum was done already.
    texts: BTreeMap<String, String>,
    /// Recordings with an English voice: their names are made from the name of the voice.
    recordings: Vec<(String, String)>,
}

// ---- a video

/// Gives a video today's names. The error is for the user: the video cannot be used before the next start.
pub(crate) fn bring_video(folder: &Path) -> Result<(), &'static str> {
    let failed = |e: io::Error| {
        takeworks_video::diagnostic!("could not bring {} to the new names: {e}", folder.display());
        STUCK
    };
    let Ok(about) = fs::read(folder.join("app.json")) else { return Ok(()) };
    // a file nobody can read is told about when it is opened
    let Ok(about) = serde_json::from_slice::<Value>(&about) else { return Ok(()) };
    let journal = folder.join(JOURNAL);
    if about[NAMES].as_u64().is_some() {
        // the last step of an earlier start
        if journal.is_file() && is_ours(&journal) {
            fs::remove_file(&journal).map_err(failed)?;
        }
        return Ok(());
    }
    let is_new = !is_ours(&journal);
    if is_new && is_at_work(folder, &about) {
        return Err(AT_WORK);
    }
    carry_out(folder, is_new, about["session_id"].is_string(), &mut || Ok(())).map_err(failed)
}

fn is_ours(journal: &Path) -> bool {
    fs::read(journal).is_ok_and(|text| serde_json::from_slice::<Plan>(&text).is_ok())
}

fn is_at_work(folder: &Path, about: &Value) -> bool {
    let is_marked = ["current", "editing", "dang"].iter().any(|field| !about[*field].is_null());
    let is_recent = |file: &str| {
        let changed = fs::metadata(folder.join(file)).and_then(|about| about.modified());
        changed.is_ok_and(|changed| SystemTime::now().duration_since(changed).unwrap_or_default() < JUST_NOW)
    };
    is_marked && ["app.json", "web", "web/index.html"].into_iter().any(is_recent)
}

/// `step` is asked before each change on the disk. Tests stop there.
fn carry_out(
    folder: &Path,
    is_new: bool,
    has_session: bool,
    step: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<()> {
    let journal = folder.join(JOURNAL);
    let plan: Plan = if is_new {
        let plan = plan_for(folder)?;
        if journal.exists() {
            fs::rename(&journal, free_name(&journal))?; // a file of somebody else
        }
        step()?;
        write(&journal, &serde_json::to_vec_pretty(&plan)?, None)?;
        plan
    } else {
        serde_json::from_slice(&fs::read(&journal)?)?
    };
    for (from, to) in &plan.asides {
        // there already: this was done, and what has the name now is ours
        if !folder.join(to).exists() {
            step()?;
            rename(&folder.join(from), &folder.join(to))?;
        }
    }
    for (from, to) in &plan.moves {
        step()?;
        rename(&folder.join(from), &folder.join(to))?;
    }
    let paths = Paths::of(&plan);
    for (file, checksum) in &plan.texts {
        let place = folder.join(file);
        let Ok(old) = fs::read(&place) else { continue };
        if file == "app.json" || checksum_of(&old) != *checksum {
            continue;
        }
        // a page may have bytes that are no text: it is left alone, and shown as before
        let Ok(text) = String::from_utf8(old) else { continue };
        let new = rewritten(folder, file, &text, &paths, &plan.recordings);
        if new != text {
            step()?;
            write(&place, new.as_bytes(), Some(&place))?;
        }
    }
    let place = folder.join("app.json");
    let text = fs::read_to_string(&place).map_err(io::Error::other)?;
    let text = rewritten(folder, "app.json", &text, &paths, &plan.recordings);
    let told = if has_session { "\n  \"renamed\": true," } else { "" };
    let marked = text.replacen('{', &format!("{{\n  \"{NAMES}\": 1,{told}"), 1);
    step()?;
    write(&place, marked.as_bytes(), Some(&place))?;
    step()?;
    fs::remove_file(journal)
}

/// Looks what there is to do. Changes nothing.
fn plan_for(folder: &Path) -> io::Result<Plan> {
    let mut plan = Plan { recordings: renamed_recordings(folder), ..Plan::default() };
    let older = folder.join(OLDER_VOICES.0);
    for voice in names_in(&older).into_iter().filter(|name| name.parse::<u32>().is_ok()) {
        plan_moves(folder, &format!("{}/{voice}/", OLDER_VOICES.0), &mut plan);
    }
    if older.is_dir() {
        add_move(folder, OLDER_VOICES.0, OLDER_VOICES.1, &mut plan);
    }
    plan_moves(folder, "", &mut plan);
    for place in ["voice", "build/voice"] {
        for name in names_in(&folder.join(place)) {
            if let Some((old, new)) = plan.recordings.iter().find(|(old, _)| name.starts_with(old.as_str())) {
                let new = format!("{place}/{new}{}", &name[old.len()..]);
                add_move(folder, &format!("{place}/{name}"), &new, &mut plan);
            }
        }
    }
    for file in texts_of(folder) {
        let checksum = checksum_of(&fs::read(folder.join(&file))?);
        let today = plan.path_today(&file);
        plan.texts.insert(today, checksum);
    }
    Ok(plan)
}

fn plan_moves(folder: &Path, inside: &str, plan: &mut Plan) {
    for source in names_in(&folder.join(format!("{inside}build"))).iter().filter(|name| name.starts_with("goc-")) {
        for (old, new) in IN_A_SOURCE {
            let place = format!("{inside}build/{source}/");
            if folder.join(format!("{place}{old}")).exists() {
                add_move(folder, &format!("{place}{old}"), &format!("{place}{new}"), plan);
            }
        }
    }
    for (old, new) in FILES {
        let Some(beginning) = old.strip_suffix('*') else {
            if folder.join(format!("{inside}{old}")).exists() {
                add_move(folder, &format!("{inside}{old}"), &format!("{inside}{new}"), plan);
            }
            continue;
        };
        let (place, beginning) = beginning.rsplit_once('/').map_or(("", beginning), |(place, name)| (place, name));
        let start = if place.is_empty() { inside.to_owned() } else { format!("{inside}{place}/") };
        for name in names_in(&folder.join(&start)).iter().filter(|name| name.starts_with(beginning)) {
            let old = format!("{start}{name}");
            if !plan.moves.iter().any(|(from, _)| *from == old) {
                add_move(folder, &old, &format!("{inside}{new}{}", &name[beginning.len()..]), plan);
            }
        }
    }
}

/// Plans one name, and first puts aside what has the new one already.
fn add_move(folder: &Path, old: &str, new: &str, plan: &mut Plan) {
    if folder.join(new).exists() {
        let aside = free_name(&folder.join(new));
        let aside = aside.strip_prefix(folder).unwrap_or(&aside).to_string_lossy().replace('\\', "/");
        takeworks_video::diagnostic!("{}: there was a {new} already, it is {aside} now", folder.display());
        plan.asides.push((new.to_owned(), aside));
    }
    plan.moves.push((old.to_owned(), new.to_owned()));
}

/// The same name with a number that nothing has.
fn free_name(file: &Path) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let kind = file.extension().map(|kind| format!(".{}", kind.to_string_lossy())).unwrap_or_default();
    (2..).map(|i| file.with_file_name(format!("{stem}-{i}{kind}"))).find(|file| !file.exists()).unwrap_or_default()
}

/// Done already when the old name is gone.
fn rename(from: &Path, to: &Path) -> io::Result<()> {
    if fs::symlink_metadata(from).is_err() {
        return Ok(());
    }
    if fs::symlink_metadata(to).is_ok() {
        return Err(io::Error::other(format!("{} is there already", to.display())));
    }
    fs::rename(from, to)
}

impl Plan {
    /// The path of a file once everything was done.
    fn path_today(&self, path: &str) -> String {
        let aside = self.asides.iter().find_map(|(from, to)| {
            let rest = path.strip_prefix(from.as_str()).filter(|rest| rest.is_empty() || rest.starts_with('/'))?;
            Some(format!("{to}{rest}"))
        });
        moved(&self.moves, aside.as_deref().unwrap_or(path))
    }
}

/// The path of a file once these were renamed.
fn moved(moves: &[(String, String)], path: &str) -> String {
    moves.iter().fold(path.to_owned(), |path, (from, to)| match path.strip_prefix(from.as_str()) {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
        _ => path,
    })
}

/// Every text of a video that may say one of the names, by its path today.
fn texts_of(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut inside = vec![String::new()];
    let older = names_in(&folder.join(OLDER_VOICES.0)).into_iter();
    inside.extend(older.map(|voice| format!("{}/{voice}/", OLDER_VOICES.0)));
    for start in inside {
        let places = [
            "",
            "web/",
            "ban/",
            "ban-moi/",
            "build/",
            "build/voice/",
            "voice/",
            "soi/",
            "web/khung/",
            "web/khung/tranh/",
            "web/khung/launch/",
        ];
        for place in places {
            let place = format!("{start}{place}");
            for name in names_in(&folder.join(&place)) {
                let kind = name.rsplit_once('.').map_or("", |(_, kind)| kind);
                let is_large = matches!(name.as_str(), "ve-tinh.js" | "dia-cau.js" | "luong-dat.js" | "gsap.min.js");
                let path = format!("{place}{name}");
                if matches!(kind, "html" | "json" | "md" | "js" | "css") && !is_large && folder.join(&path).is_file() {
                    found.push(path);
                }
            }
        }
    }
    found
}

/// Which recordings are made with a voice whose name changes. The name of a recording is a checksum of the voice and
/// the text, so it is known for certain, and nothing has to be recorded again.
fn renamed_recordings(folder: &Path) -> Vec<(String, String)> {
    const VOICES: [&str; 6] = ["af_heart", "af_bella", "am_michael", "am_fenrir", "bf_emma", "bm_george"];
    let code = |set: &str, voice: &str, text: &str| {
        checksum_of(format!("en|{set}:{voice}|{text}").as_bytes())[..12].to_owned()
    };
    let takes = fs::read(folder.join("voice/takes.json")).unwrap_or_default();
    let takes: BTreeMap<String, Value> = serde_json::from_slice(&takes).unwrap_or_default();
    let renamed = takes.iter().filter_map(|(name, take)| {
        let text = take["text"].as_str()?;
        let voice = VOICES.iter().find(|voice| code("may", voice, text) == *name)?;
        Some((name.clone(), code("kokoro", voice, text)))
    });
    renamed.collect()
}

fn checksum_of(content: &[u8]) -> String {
    Sha1::digest(content).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn names_in(folder: &Path) -> Vec<String> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut names: Vec<String> = files.filter_map(|file| file.file_name().into_string().ok()).collect();
    names.sort();
    names
}

/// Writes a file in one step. It keeps the date and the rights of `like`: photos of a page count as old when the page
/// is newer than they are. The draft always has the same name, so one that a stop left behind is used up by the next
/// start.
fn write(file: &Path, content: &[u8], like: Option<&Path>) -> io::Result<()> {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let draft = file.with_file_name(format!(".names-{name}"));
    if draft.exists() {
        fs::remove_file(&draft)?;
    }
    let mut fresh = fs::File::create_new(&draft)?;
    if let Some(like) = like {
        fresh.set_permissions(fs::metadata(like)?.permissions())?;
    }
    io::Write::write_all(&mut fresh, content)?;
    if let Some(like) = like {
        fresh.set_modified(fs::metadata(like)?.modified()?)?;
    }
    fresh.sync_all()?;
    drop(fresh);
    fs::rename(draft, file)
}

// ---- the texts

/// Paths a text may say, from the folder of the page and from that of the video.
struct Paths {
    in_page: Vec<(String, String)>,
    in_video: Vec<(String, String)>,
    quoted: Regex,
    anywhere: Regex,
}

impl Paths {
    /// The names every video may have had, and those only this one has.
    fn of(plan: &Plan) -> Self {
        let known: Vec<(String, String)> = FILES
            .iter()
            .filter(|(old, _)| !old.ends_with('*'))
            .map(|(old, new)| ((*old).to_owned(), (*new).to_owned()))
            .collect();
        let mut in_video: BTreeMap<String, String> =
            known.iter().map(|(old, _)| (old.clone(), moved(&known, old))).collect();
        in_video.extend(plan.moves.iter().chain(&plan.asides).map(|(old, _)| (old.clone(), plan.path_today(old))));
        let in_video: Vec<(String, String)> = in_video.into_iter().collect();
        let in_page: Vec<(String, String)> = in_video
            .iter()
            .filter_map(|(old, new)| Some((old.strip_prefix("web/")?.to_owned(), new.strip_prefix("web/")?.to_owned())))
            .collect();
        let mut names: Vec<String> = in_page.iter().map(|(old, _)| regex::escape(old)).collect();
        // the longest first, or `khung/` would win over `khung/tranh/`
        names.sort_by_key(|name| std::cmp::Reverse(name.len()));
        let names = names.join("|");
        Self {
            quoted: Regex::new(&format!(r#"(["'`(=]\s*(?:\./)?)({names})"#)).unwrap(),
            anywhere: Regex::new(&format!(r"(^|[^\w/.-])({names})")).unwrap(),
            in_page,
            in_video,
        }
    }

    /// Replaces paths where they begin, if the whole name ends there too.
    fn replace(&self, text: &str, begins: &Regex) -> String {
        let mut out = String::with_capacity(text.len());
        let mut done = 0;
        while let Some(found) = begins.captures_at(text, done) {
            let (all, name) = (found.get(0).unwrap(), &found[2]);
            let rest = &text[all.end()..];
            // a folder needs its slash: "anh" alone may be a word of the page
            let is_whole = if name.contains('.') {
                !rest.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '-' | '_'))
            } else {
                rest.starts_with('/')
            };
            let new = self.in_page.iter().find(|(old, _)| old == name).filter(|_| is_whole);
            out += &text[done..all.start()];
            out += &found[1];
            out += new.map_or(name, |(_, new)| new);
            done = all.end();
        }
        out + &text[done..]
    }

    /// The new path of a file in the folder of the video.
    fn in_video(&self, path: &str) -> Option<String> {
        let fits =
            |old: &str| path.strip_prefix(old).is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?']));
        let (old, new) = self.in_video.iter().filter(|(old, _)| fits(old)).max_by_key(|(old, _)| old.len())?;
        Some(format!("{new}{}", &path[old.len()..]))
    }
}

fn rewritten(folder: &Path, file: &str, text: &str, paths: &Paths, recordings: &[(String, String)]) -> String {
    let text = match file.rsplit_once('.').map_or("", |(_, kind)| kind) {
        "json" => in_json(folder, text, paths, recordings),
        "html" => in_page(text, paths),
        "md" => paths.replace(&our_names(text), &paths.anywhere),
        _ => paths.replace(&our_names(text), &paths.quoted),
    };
    if file.ends_with("kit/paintings/paintings.js") {
        return text.replace("\"nen/\"", "\"grounds/\"");
    }
    text
}

fn our_names(text: &str) -> String {
    OURS_IN_PAGES.iter().fold(text.to_owned(), |text, (old, new)| old.replace_all(&text, *new).into_owned())
}

/// The marks of ours that this page has.
struct Marks {
    classes: Vec<(&'static str, &'static str)>,
    ids: Vec<(&'static str, &'static str)>,
}

impl Marks {
    /// `ten` or `dong` may be the word of an agent for something else, so they only count on pages the app made.
    fn of(page: &str) -> Self {
        let is_cut = page.contains("id=\"hop\"") && page.contains("id=\"phim\"");
        let is_captioned = ["class=cau", "class=\"cau\"", ".cau", "const Phu="].iter().any(|mark| page.contains(mark));
        let mut classes = Vec::new();
        if is_cut {
            classes.extend(CUT_CLASSES);
        }
        if is_captioned {
            classes.extend(CAPTION_CLASSES);
        }
        Self { classes, ids: if is_cut { CUT_IDS.to_vec() } else { Vec::new() } }
    }

    fn new_name(list: &[(&'static str, &'static str)], old: &str) -> Option<&'static str> {
        list.iter().find(|(name, _)| *name == old).map(|(_, new)| *new)
    }

    fn classes(&self, list: &str) -> String {
        list.split(' ').map(|class| Self::new_name(&self.classes, class).unwrap_or(class)).collect::<Vec<_>>().join(" ")
    }

    /// `class="clip ghi"`, also in the text of a script.
    fn attributes(&self, text: &str) -> String {
        let new = |found: &Captures| {
            let quote = &found[2];
            // without quotes the value ends at the space
            let (value, rest) = if quote.is_empty() {
                found[3].split_at(found[3].find(' ').unwrap_or(found[3].len()))
            } else {
                (&found[3], "")
            };
            let value = if &found[1] == "class" {
                self.classes(value)
            } else {
                Self::new_name(&self.ids, value).unwrap_or(value).to_owned()
            };
            format!("{}={quote}{value}{rest}", &found[1])
        };
        ATTRIBUTE.replace_all(text, new).into_owned()
    }

    /// `#hop`, `.clip.ghi`.
    fn selectors(&self, text: &str) -> String {
        let new = |found: &Captures| {
            let list = if &found[1] == "." { &self.classes } else { &self.ids };
            let new = Self::new_name(list, &found[2]).filter(|_| found[3].is_empty());
            format!("{}{}{}", &found[1], new.unwrap_or(&found[2]), &found[3])
        };
        SELECTOR.replace_all(text, new).into_owned()
    }

    /// In a script only texts that look like a selector, and the calls that take a bare name.
    fn script(&self, text: &str) -> String {
        let is_selector = |text: &str| {
            let fits = |c: char| c.is_ascii_alphanumeric() || " _-.#>+~:,*()[]=\"'`".contains(c);
            !text.starts_with('/') && text.chars().all(fits)
        };
        let text = QUOTED.replace_all(text, |found: &Captures| {
            if is_selector(&found[0]) { self.selectors(&found[0]) } else { found[0].to_owned() }
        });
        let text = NAMED_IN_CODE.replace_all(&text, |found: &Captures| {
            let list = if found[1].starts_with("getElementById") { &self.ids } else { &self.classes };
            format!("{}{}{}{}", &found[1], &found[2], Self::new_name(list, &found[3]).unwrap_or(&found[3]), &found[4])
        });
        self.attributes(&text)
    }
}

fn in_page(page: &str, paths: &Paths) -> String {
    let marks = Marks::of(page);
    let (mut out, mut done) = (String::with_capacity(page.len()), 0);
    for part in PART.captures_iter(page) {
        let all = part.get(0).unwrap();
        out += &marks.attributes(&page[done..all.start()]);
        if let Some(style) = part.get(2) {
            out += &format!("{}{}{}", &part[1], marks.selectors(style.as_str()), &part[3]);
        } else {
            let script = if part[4].contains("application/json") {
                edited(&part[5], &marks)
            } else {
                globals(&marks.script(&part[5]))
            };
            out += &format!("{}{script}{}", &part[4], &part[6]);
        }
        done = all.end();
    }
    out += &marks.attributes(&page[done..]);
    if !marks.classes.is_empty() {
        for (old, new) in [
            ("data-cao", "data-tw-height"),
            ("dataset.cao", "dataset.twHeight"),
            ("data-phu", "data-tw-captions"),
            ("dataset.phu", "dataset.twCaptions"),
        ] {
            out = out.replace(old, new);
        }
    }
    paths.replace(&our_names(&out), &paths.quoted)
}

/// The two scripts of the app that a page calls by name. What they say inside stays.
fn globals(script: &str) -> String {
    const END: &str = "return{toi}})()";
    let mut script = script.to_owned();
    for (old, new) in [("Goc", "SourceFilm"), ("Phu", "WordCaptions")] {
        script = script.replace(&format!("{old}.toi("), &format!("{new}.at("));
        let Some(start) = script.find(&format!("const {old}=(")) else { continue };
        let Some(end) = script[start..].find(END).map(|end| start + end) else { continue };
        script.replace_range(end..end + END.len(), "return{at:toi}})()");
        script.replace_range(start..start + 6 + old.len(), &format!("const {new}"));
    }
    script
}

/// Edits by hand find a thing by its id or its classes.
fn edited(json: &str, marks: &Marks) -> String {
    let json = EDITED_CLASS
        .replace_all(json, |found: &Captures| format!("{}{}{}", &found[1], marks.classes(&found[2]), &found[3]));
    let new = |found: &Captures| {
        format!("{}{}{}", &found[1], Marks::new_name(&marks.ids, &found[2]).unwrap_or(&found[2]), &found[3])
    };
    EDITED_PATH.replace_all(&json, new).into_owned()
}

/// Only whole values that are a path of a file that is there, a voice or a recording. The rest of the file stays
/// byte by byte.
fn in_json(folder: &Path, text: &str, paths: &Paths, recordings: &[(String, String)]) -> String {
    let marks = Marks::of(&fs::read_to_string(folder.join("web/index.html")).unwrap_or_default());
    let marks = if marks.classes.is_empty() { Marks::of_new(folder) } else { marks };
    let text = VOICE.replace_all(text, "\"kokoro:$1\"");
    let text = JSON_TEXT.replace_all(&text, |found: &Captures| {
        let (value, colon) = (&found[1], found.get(2).map_or("", |colon| colon.as_str()));
        let is_there = |path: &str| folder.join(path.split('?').next().unwrap_or_default()).exists();
        let new = if let Some((_, new)) = recordings.iter().find(|(old, _)| old == value) {
            Some(new.clone())
        } else if !colon.is_empty() || value.contains('\\') || !value.contains(['/', '.']) {
            None
        } else if let Some((id, path)) = value.strip_prefix("/p/").and_then(|path| path.split_once('/')) {
            paths.in_video(path).map(|path| format!("/p/{id}/{path}"))
        } else {
            let in_page = paths.in_video(&format!("web/{value}")).filter(|new| is_there(new));
            let in_page = in_page.and_then(|new| Some(new.strip_prefix("web/")?.to_owned()));
            in_page.or_else(|| paths.in_video(value).filter(|new| is_there(new)))
        };
        new.map_or_else(|| found[0].to_owned(), |new| format!("\"{new}\"{colon}"))
    });
    edited(&text, &marks)
}

impl Marks {
    /// The same for a page that was rewritten already.
    fn of_new(folder: &Path) -> Self {
        let page = fs::read_to_string(folder.join("web/index.html")).unwrap_or_default();
        let is_cut = page.contains("id=\"tw-frame\"") && page.contains("id=\"tw-footage\"");
        let mut classes = if is_cut { CUT_CLASSES.to_vec() } else { Vec::new() };
        if page.contains("tw-words") {
            classes.extend(CAPTION_CLASSES);
        }
        Self { classes, ids: if is_cut { CUT_IDS.to_vec() } else { Vec::new() } }
    }
}

// ---- everything else

/// Gives settings, voices and the user's library today's names. Runs before any of them is read.
pub fn bring_folders(library: &Path, community: &Path, settings: &Path, voices: &Path) {
    let tell = |what: &str, result: io::Result<()>| {
        if let Err(e) = result {
            // never what a file says: one of them holds keys
            takeworks_video::diagnostic!("could not bring {what} to the new names, the old file is still there: {e}");
        }
    };
    tell("the settings", bring_settings(settings));
    tell("the keys", rename(&settings.join("khoa.json"), &settings.join("keys.json")));
    for item in ["anh", "viet", "nghe"] {
        tell("a voice", bring_downloads(&voices.join(item)));
    }
    for (old, new) in VOICES {
        tell(&format!("the voice folder {old}"), rename(&voices.join(old), &voices.join(new)));
    }
    tell("the music", rename(&library.join("nhac"), &library.join("music")));
    tell("the projects", bring_projects(library));
    for skills in [library.join("skills"), library.join("skills/.removed"), community.to_owned()] {
        for skill in names_in(&skills) {
            tell(&format!("the skill {skill}"), bring_skill(&skills.join(skill)));
        }
    }
}

fn bring_settings(folder: &Path) -> io::Result<()> {
    let old = folder.join("cai-dat.json");
    let Ok(text) = fs::read_to_string(&old) else { return Ok(()) };
    let new = VOICE.replace_all(&text, "\"kokoro:$1\"");
    if new != text {
        write(&old, new.as_bytes(), Some(&old))?;
    }
    rename(&old, &folder.join("settings.json"))
}

fn bring_projects(library: &Path) -> io::Result<()> {
    let old = library.join("du-an.json");
    let Ok(text) = fs::read_to_string(&old) else { return Ok(()) };
    let new = VOICE.replace_all(&text, "\"kokoro:$1\"");
    if new != text {
        write(&old, new.as_bytes(), Some(&old))?;
    }
    rename(&old, &library.join("projects.json"))
}

/// Downloads that were not complete go on where they stopped.
fn bring_downloads(folder: &Path) -> io::Result<()> {
    for place in ["", "mo-hinh", "mo-hinh/voices"] {
        for name in names_in(&folder.join(place)).iter().filter(|name| name.ends_with(".tai")) {
            let old = folder.join(place).join(name);
            rename(&old, &old.with_extension("part"))?;
        }
    }
    Ok(())
}

/// The kit a skill draws with, and the page it was saved from.
fn bring_skill(folder: &Path) -> io::Result<()> {
    let about = folder.join("SKILL.md");
    if let Ok(text) = fs::read_to_string(&about) {
        static PACK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^(\s*pack:\s*)tranh\s*$").unwrap());
        let new = PACK.replace(&text, "${1}paintings");
        if new != text {
            write(&about, new.as_bytes(), Some(&about))?;
        }
    }
    let page = folder.join("examples/page.html");
    if let Ok(text) = fs::read_to_string(&page) {
        let new = in_page(&text, &Paths::of(&Plan::default()));
        if new != text {
            write(&page, new.as_bytes(), Some(&page))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
