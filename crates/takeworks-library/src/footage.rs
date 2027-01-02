//! The user's own clips, pictures and sounds.
//!
//! Each file is stored once and belongs to a level: every project (`all`), one project
//! (`project:<id>`) or one video (`video:<id>`). A video looks near to far, so the same name at
//! a nearer level wins.
//!
//! Files in a linked folder belong to a level too, but stay where they are.

use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::{
    Error, Library, LinkedFolder, MediaInfo, Result, clicks, layout, linked_folders::FolderState, probe, store, taken,
    text::limit,
};

/// Largest file accepted: 8 GB.
pub const MAX_FOOTAGE_BYTES: u64 = 8 << 30;
pub(crate) const EVERYWHERE: &str = "all";

/// What a file is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs, reason = "the names say it")]
pub enum FootageKind {
    #[default]
    Video,
    Image,
    Audio,
}

impl FootageKind {
    /// The kind for a file name, from its extension.
    pub fn of(name: &str) -> Option<Self> {
        match extension(name).as_str() {
            "mp4" | "mov" | "m4v" | "webm" | "mkv" | "avi" => Some(Self::Video),
            "jpg" | "jpeg" | "png" | "webp" | "heic" | "tiff" | "gif" => Some(Self::Image),
            "mp3" | "m4a" | "wav" | "aac" | "flac" | "aif" | "aiff" | "ogg" => Some(Self::Audio),
            _ => None,
        }
    }

    /// Whether a file of this kind has what it needs to be used.
    pub(crate) fn can_use(self, info: &MediaInfo) -> bool {
        let has_picture = info.size.is_some_and(|(width, _)| width > 0);
        match self {
            Self::Audio => info.has_sound,
            Self::Image => has_picture,
            Self::Video => has_picture && info.seconds > 0.0,
        }
    }
}

/// One file at one level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Footage {
    /// Never changes.
    pub id: String,
    /// Shown to the user, unique within its level.
    pub name: String,
    /// What it is.
    pub kind: FootageKind,
    /// The level it belongs to.
    pub scope: String,
    /// Name of the stored file. Levels can share one. For a file in a linked folder, its place in that folder.
    pub file: String,
    /// Size in bytes.
    pub size: u64,
    /// Seconds since 1970.
    pub added: f64,
    /// Source to show on screen, if the user gave one.
    #[serde(default)]
    pub credit: String,
    /// Web address it was downloaded from. Empty for a file the user brought.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// The linked folder it is in. Empty for a file in the library.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Length. `None` for a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// Whether there is sound. `None` for a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    /// Width in pixels.
    #[serde(default, rename = "w", skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height in pixels.
    #[serde(default, rename = "h", skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// When it was taken, if the camera or the name says it: `2026-03-14 09:30`, or only the day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taken: Option<String>,
}

impl Footage {
    /// `source` is the file it was read from, `self.name` the name the user gave.
    pub(crate) fn measure(&mut self, info: &MediaInfo, source: &Path) {
        let is_timed = self.kind != FootageKind::Image;
        (self.seconds, self.sound) = (is_timed.then_some(info.seconds), is_timed.then_some(info.has_sound));
        (self.width, self.height) = info.size.unzip();
        self.taken = match self.kind {
            FootageKind::Audio => None,
            FootageKind::Image => taken::of_picture(source),
            FootageKind::Video => info.taken.clone(),
        };
        if self.taken.is_none() && self.kind != FootageKind::Audio {
            self.taken = taken::in_name(&self.name);
        }
    }
}

/// What the user named with `@`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mentioned {
    /// Files, longest names first.
    pub files: Vec<Footage>,
    /// Linked folders that can be read now.
    pub folders: Vec<LinkedFolder>,
    /// Names of linked folders that cannot be read now.
    pub missing: Vec<String>,
}

/// Whether the library can keep a file with this name.
pub fn is_footage(name: &str) -> bool {
    FootageKind::of(name).is_some()
}

/// A change to a file. Missing fields stay as they are.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
#[allow(missing_docs, reason = "same fields as Footage")]
pub struct FootageEdit {
    pub name: Option<String>,
    pub scope: Option<String>,
    pub credit: Option<String>,
}

/// The video that is looking for footage.
#[derive(Debug, Clone, Copy)]
pub struct VideoRef<'a> {
    /// Video id.
    pub id: &'a str,
    /// Its project, if it has one.
    pub project: Option<&'a str>,
}

impl Library {
    /// Every file at every level: those in the library, oldest first, then those in linked folders.
    pub fn footage(&self) -> Result<Vec<Footage>> {
        let mut all = self.stored_footage()?;
        all.extend(self.linked_footage()?);
        Ok(all)
    }

    /// Only what is kept in the library itself. What is saved starts from this.
    pub(crate) fn stored_footage(&self) -> Result<Vec<Footage>> {
        store::read_or_default(&self.footage_folder().join("library.json"))
    }

    /// Where a file's original is.
    pub fn footage_file(&self, footage: &Footage) -> PathBuf {
        if footage.folder.is_empty() {
            return self.footage_folder().join("files").join(&footage.file);
        }
        let folders = self.linked_folders().unwrap_or_default();
        folders.iter().find(|f| f.id == footage.folder).map(|f| f.path.join(&footage.file)).unwrap_or_default()
    }

    /// Where a file's small picture is. Sounds have none.
    pub fn footage_thumbnail(&self, footage: &Footage) -> PathBuf {
        self.footage_folder().join("thumbs").join(format!("{}.jpg", footage.id))
    }

    /// The same, drawn first when it is not there. A linked folder can hold many files, so theirs wait until someone
    /// looks.
    pub fn drawn_thumbnail(&self, footage: &Footage) -> Result<PathBuf> {
        let thumbnail = self.footage_thumbnail(footage);
        if !thumbnail.is_file() {
            self.draw_thumbnail(footage)?;
        }
        Ok(thumbnail)
    }

    /// Copies a file into the library. Adding the same file to the same level again returns the first entry.
    pub fn add_footage(&self, source: &Path, name: &str, scope: &str, credit: &str) -> Result<Footage> {
        self.add_download(source, name, scope, credit, "")
    }

    /// Like [`Library::add_footage`], for a file the app downloaded from `address`.
    pub fn add_download(&self, source: &Path, name: &str, scope: &str, credit: &str, address: &str) -> Result<Footage> {
        let mut name = limit(&plain(name), 120);
        if name.is_empty() {
            name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
        }
        if !is_scope(scope) {
            return Err(Error::BadScope);
        }
        let kind = FootageKind::of(&name).ok_or(Error::UnsupportedFile)?;
        let size = fs::metadata(source)?.len();
        if !(1..=MAX_FOOTAGE_BYTES).contains(&size) {
            return Err(Error::BadFileSize);
        }
        let info = probe::probe(source);
        if !kind.can_use(&info) {
            return Err(Error::UnreadableFile);
        }
        let file = format!("{}.{}", &fingerprint(source)?[..24], extension(&name));

        let _turn = self.write_turn();
        let mut all = self.stored_footage()?;
        if let Some(same) = all.iter().find(|f| f.file == file && f.scope == scope) {
            return Ok(same.clone());
        }
        self.store_original(source, &file)?;
        let clicks = clicks::beside(source);
        if kind == FootageKind::Video && clicks.is_file() {
            fs::copy(clicks, clicks::beside(&self.footage_folder().join("files").join(&file)))?;
        }
        let added = store::now();
        let id = format!("{:x}", Sha256::digest(format!("{file}{scope}{added}")));
        let mut footage = Footage {
            id: format!("f-{}", &id[..12]),
            name: free_name(&self.footage()?, &name, scope, None),
            kind,
            scope: scope.to_owned(),
            file,
            size,
            added,
            credit: limit(&plain(credit), 200),
            source: if address.starts_with("https://") { limit(address, 300) } else { String::new() },
            folder: String::new(),
            seconds: None,
            sound: None,
            width: None,
            height: None,
            taken: None,
        };
        footage.measure(&info, source);
        all.push(footage.clone());
        self.save_footage(&all)?;
        self.draw_thumbnail(&footage)?;
        Ok(footage)
    }

    /// Renames a file, moves it to another level or changes its source.
    pub fn edit_footage(&self, id: &str, edit: &FootageEdit) -> Result<Footage> {
        let _turn = self.write_turn();
        let mut all = self.stored_footage()?;
        let Some(i) = all.iter().position(|f| f.id == id) else {
            let is_linked = self.linked_footage()?.iter().any(|f| f.id == id);
            return Err(if is_linked { Error::LinkedFootage } else { Error::NoSuchFootage });
        };
        let mut new = all[i].clone();
        let others = || all.iter().filter(|f| f.id != id);
        if let Some(scope) = &edit.scope {
            if !is_scope(scope) {
                return Err(Error::BadScope);
            }
            if others().any(|f| f.file == new.file && f.scope == *scope) {
                return Err(Error::AlreadyThere);
            }
            new.scope = scope.clone();
        }
        if let Some(name) = &edit.name {
            let name = limit(&plain(name), 120);
            if stem(&name).trim_matches('.').is_empty() {
                return Err(Error::FootageNeedsName);
            }
            let kept = extension(&new.file);
            new.name = if extension(&name) == kept { name } else { format!("{name}.{kept}") };
        }
        if others().any(|f| f.scope == new.scope && key(&f.name) == key(&new.name)) {
            return Err(Error::FootageNameTaken);
        }
        if let Some(credit) = &edit.credit {
            new.credit = limit(&plain(credit), 200);
        }
        all[i] = new.clone();
        self.save_footage(&all)?;
        Ok(new)
    }

    /// Forgets a file. The original goes too when no other level uses it.
    pub fn remove_footage(&self, id: &str) -> Result<()> {
        let _turn = self.write_turn();
        let mut all = self.stored_footage()?;
        let Some(i) = all.iter().position(|f| f.id == id) else {
            let is_linked = self.linked_footage()?.iter().any(|f| f.id == id);
            return if is_linked { Err(Error::LinkedFootage) } else { Ok(()) };
        };
        let gone = all.remove(i);
        self.save_footage(&all)?;
        remove_if_there(&self.footage_thumbnail(&gone))?;
        if all.iter().any(|f| f.file == gone.file) { Ok(()) } else { self.remove_original(&gone) }
    }

    /// A project or video is gone: its files move up to every project, so nothing the user brought is lost.
    /// What was only downloaded for it goes with it.
    pub fn release_footage(&self, scope: &str) -> Result<()> {
        let _turn = self.write_turn();
        if scope != EVERYWHERE {
            self.release_folders(scope)?;
        }
        let mut all = self.stored_footage()?;
        while let Some(i) = all.iter().position(|f| f.scope == scope && scope != EVERYWHERE) {
            if !all[i].source.is_empty() {
                let gone = all.remove(i);
                remove_if_there(&self.footage_thumbnail(&gone))?;
                if !all.iter().any(|f| f.file == gone.file) {
                    self.remove_original(&gone)?;
                }
                continue;
            }
            if all.iter().any(|f| f.scope == EVERYWHERE && f.file == all[i].file) {
                let copy = all.remove(i);
                remove_if_there(&self.footage_thumbnail(&copy))?;
                continue;
            }
            all[i].name = free_name(&all, &all[i].name, EVERYWHERE, Some(i));
            all[i].scope = EVERYWHERE.to_owned();
        }
        self.save_footage(&all)
    }

    /// Files a video may use, nearest first. A nearer file hides a farther one with the same name.
    pub fn footage_for(&self, video: VideoRef) -> Result<Vec<Footage>> {
        let all = self.footage()?;
        let mut seen = HashSet::new();
        let mut found = Vec::new();
        for level in levels(video) {
            let mut here: Vec<&Footage> = all.iter().filter(|f| f.scope == level).collect();
            // what the user put in the library comes before what merely lies in a folder
            here.sort_by(|a, b| {
                a.folder.is_empty().cmp(&b.folder.is_empty()).reverse().then(b.added.total_cmp(&a.added))
            });
            found.extend(here.into_iter().filter(|f| seen.insert(key(&f.name))).cloned());
        }
        Ok(found)
    }

    /// The nearest file with this name, with or without its extension, or else one whose name contains it.
    pub fn find_footage(&self, video: VideoRef, name: &str) -> Result<Option<Footage>> {
        let files = self.footage_for(video)?;
        let wanted = key(name.trim_start_matches('@'));
        if wanted.is_empty() {
            return Ok(None);
        }
        let found = files
            .iter()
            .find(|f| key(&f.name) == wanted)
            .or_else(|| files.iter().find(|f| key(stem(&f.name)) == wanted))
            .or_else(|| files.iter().find(|f| key(&f.name).contains(&wanted)));
        Ok(found.cloned())
    }

    /// Files named with `@` in what the user wrote, longest names first.
    pub fn mentioned_footage(&self, video: VideoRef, text: &str) -> Result<Vec<Footage>> {
        Ok(self.mentioned(video, text)?.files)
    }

    /// Files and linked folders named with `@` in what the user wrote.
    pub fn mentioned(&self, video: VideoRef, text: &str) -> Result<Mentioned> {
        let mut mentioned = Mentioned::default();
        if !text.contains('@') {
            return Ok(mentioned);
        }
        enum Named {
            File(Footage),
            Folder(LinkedFolder, FolderState),
        }
        let levels = levels(video);
        let folders = self.folder_views()?.into_iter().filter(|view| levels.contains(&view.folder.scope));
        let mut all: Vec<(String, Named)> =
            folders.map(|view| (key(&view.folder.name), Named::Folder(view.folder, view.state))).collect();
        for file in self.footage_for(video)? {
            all.push((key(&file.name), Named::File(file)));
        }
        // `@Trip 2` is not `@Trip`
        all.sort_by_key(|(name, _)| std::cmp::Reverse(name.chars().count()));
        let mut text = key(text);
        // names as they are written win; what is left may have `-` or `_` where the name has a space
        for spelling in [Spelling::Exact, Spelling::Loose] {
            all.retain(|(name, named)| {
                let found = match named {
                    Named::File(_) => {
                        [name.as_str(), stem(name)].iter().any(|name| take_mention(&mut text, name, spelling))
                    }
                    Named::Folder(..) => take_mention(&mut text, name, spelling),
                };
                match named {
                    _ if !found => {}
                    Named::File(file) => mentioned.files.push(file.clone()),
                    Named::Folder(folder, FolderState::Ready) => mentioned.folders.push(folder.clone()),
                    Named::Folder(folder, _) => mentioned.missing.push(folder.name.clone()),
                }
                !found
            });
        }
        Ok(mentioned)
    }

    /// Removes a file of the library that nothing uses any more, and its list of clicks.
    fn remove_original(&self, gone: &Footage) -> Result<()> {
        let file = self.footage_file(gone);
        remove_if_there(&clicks::beside(&file))?;
        remove_if_there(&file)
    }

    pub(crate) fn footage_folder(&self) -> PathBuf {
        self.user.join(layout::FOOTAGE)
    }

    /// Folders the user said yes to reading files from, besides linked folders and the library itself.
    pub fn allowed_folders(&self) -> Result<Vec<PathBuf>> {
        store::read_or_default(&self.footage_folder().join("allowed.json"))
    }

    /// Remembers that the user allows reading files from this folder.
    pub fn allow_folder(&self, folder: &Path) -> Result<()> {
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_path_buf());
        let _turn = self.write_turn();
        let mut all = self.allowed_folders()?;
        if !all.contains(&folder) {
            all.push(folder);
            store::write_json(&self.footage_folder().join("allowed.json"), &all)?;
        }
        Ok(())
    }

    /// Whether the app may read this file without asking the user: it is in the library, in a linked folder, or in a
    /// folder the user allowed.
    pub fn may_read(&self, file: &Path) -> Result<bool> {
        let Some(folder) = file.parent().and_then(|folder| folder.canonicalize().ok()) else { return Ok(false) };
        let library = self.user.canonicalize().unwrap_or_else(|_| self.user.clone());
        if folder.starts_with(&library) {
            return Ok(true);
        }
        let linked = self.linked_folders()?.into_iter().map(|folder| folder.path);
        let allowed = self.allowed_folders()?;
        Ok(linked.chain(allowed).any(|base| base.canonicalize().is_ok_and(|base| folder.starts_with(base))))
    }

    fn save_footage(&self, all: &[Footage]) -> Result<()> {
        store::write_json(&self.footage_folder().join("library.json"), &all)
    }

    fn store_original(&self, source: &Path, file: &str) -> Result<()> {
        let target = self.footage_folder().join("files").join(file);
        if !target.exists() {
            fs::create_dir_all(self.footage_folder().join("files"))?;
            let partial = target.with_extension("part");
            fs::copy(source, &partial)?; // a clone on APFS, so it takes no extra space
            fs::rename(&partial, &target)?;
        }
        Ok(())
    }

    fn draw_thumbnail(&self, footage: &Footage) -> Result<()> {
        if footage.kind != FootageKind::Audio {
            fs::create_dir_all(self.footage_folder().join("thumbs"))?;
            let at = footage.seconds.map(|seconds| seconds * 0.1);
            probe::thumbnail(&self.footage_file(footage), &self.footage_thumbnail(footage), at);
        }
        Ok(())
    }
}

/// The levels a video sees, nearest first.
fn levels(video: VideoRef) -> Vec<String> {
    let mut levels = vec![format!("video:{}", video.id)];
    levels.extend(video.project.filter(|p| !p.is_empty()).map(|p| format!("project:{p}")));
    levels.push(EVERYWHERE.to_owned());
    levels
}

/// Whether the text names a level. Whether that project or video exists is for the caller to check.
pub(crate) fn is_scope(scope: &str) -> bool {
    let id = scope.strip_prefix("project:").or_else(|| scope.strip_prefix("video:"));
    let valid =
        |id: &str| (1..=80).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    scope == EVERYWHERE || id.is_some_and(valid)
}

/// Composed characters and single spaces, so names typed on different keyboards match.
pub(crate) fn plain(text: &str) -> String {
    text.nfc().filter(|c| *c != '\0').collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn key(name: &str) -> String {
    plain(name).to_lowercase()
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |(stem, _)| if stem.is_empty() { name } else { stem })
}

fn extension(name: &str) -> String {
    name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map_or(String::new(), |(_, end)| end.to_lowercase())
}

/// The name, or `name 2.mp4`, `name 3.mp4` when the level already has it.
pub(crate) fn free_name(all: &[Footage], name: &str, scope: &str, ignore: Option<usize>) -> String {
    let taken = |name: &str| {
        all.iter().enumerate().any(|(i, f)| Some(i) != ignore && f.scope == scope && key(&f.name) == key(name))
    };
    let (start, end) = (stem(name), &name[stem(name).len()..]);
    let mut candidate = name.to_owned();
    let mut n = 2;
    while taken(&candidate) {
        candidate = format!("{start} {n}{end}");
        n += 1;
    }
    candidate
}

#[derive(Clone, Copy)]
enum Spelling {
    Exact,
    /// A space, `-` and `_` are the same.
    Loose,
}

impl Spelling {
    /// As long as the text it is made from, so places in one are places in the other.
    fn of(self, text: &str) -> String {
        match self {
            Self::Exact => text.to_owned(),
            Self::Loose => text.replace(['-', '_'], " "),
        }
    }
}

/// Removes every `@name` from the text and says whether there was one. `@cat` does not match `@cat2` or `@cat.mov`.
fn take_mention(text: &mut String, name: &str, spelling: Spelling) -> bool {
    let mention = spelling.of(&format!("@{name}"));
    let mut found = false;
    let mut from = 0;
    while let Some(at) = spelling.of(&text[from..]).find(&mention).map(|i| i + from) {
        let end = at + mention.len();
        let starts_word = text[..at].chars().next_back().is_none_or(char::is_whitespace);
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let goes_on = text[end..].chars().take_while(|c| is_word(*c) || ".-".contains(*c)).any(is_word);
        if starts_word && !goes_on {
            text.replace_range(at..end, " ");
            found = true;
            from = at + 1;
        } else {
            from = end;
        }
    }
    found
}

fn fingerprint(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 1 << 20];
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(format!("{:x}", hash.finalize())),
            n => hash.update(&buffer[..n]),
        }
    }
}

pub(crate) fn remove_if_there(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
