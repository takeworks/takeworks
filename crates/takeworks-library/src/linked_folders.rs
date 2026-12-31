//! Folders on the user's computer whose files can be used without copying them into the library.
//!
//! The app only reads them. It remembers which files it saw, so an unchanged file is not opened again.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Mutex, PoisonError,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{
    Error, Footage, FootageKind, Library, MAX_FOOTAGE_BYTES, Result,
    footage::{EVERYWHERE, free_name, is_scope, key, plain, remove_if_there},
    probe, store,
    text::limit,
};

/// The most files read in one folder.
pub const MOST_LINKED_FILES: usize = 1000;
/// How many folders deep it looks.
const DEEPEST: usize = 6;
/// Files opened at the same time.
const READERS: usize = 4;
/// Folders that macOS shows as one file, and those of programs.
const CLOSED_FOLDERS: [&str; 8] =
    [".app", ".photoslibrary", ".imovielibrary", ".fcpbundle", ".tvlibrary", ".musiclibrary", "node_modules", "venv"];
/// A picture of a password is still a password.
const PRIVATE_NAMES: [&str; 7] =
    ["password", "passcode", "mật khẩu", "mat khau", "recovery code", "seed phrase", "private key"];

/// A folder the user chose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedFolder {
    /// Never changes, also when the folder is chosen again somewhere else.
    pub id: String,
    /// Shown to the user, unique.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// The level it belongs to.
    pub scope: String,
    /// Seconds since 1970.
    pub added: f64,
}

/// Whether the files of a folder can be used now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FolderState {
    /// It can be read.
    Ready,
    /// It was renamed, moved or deleted, or its drive is not connected.
    Missing,
    /// The system does not let the app read it.
    Denied,
}

/// A linked folder with what is in it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FolderView {
    /// The folder.
    #[serde(flatten)]
    pub folder: LinkedFolder,
    /// Whether it can be used now.
    pub state: FolderState,
    /// How many files the app can use.
    pub files: usize,
    /// It holds more files than the app reads.
    pub is_cut_off: bool,
}

/// A file and when it changed last.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Seen {
    modified: f64,
    /// `None`: it could not be read, and is not tried again until it changes.
    footage: Option<Footage>,
    file: String,
    size: u64,
    /// Whether it was looked at since the app reads when a file was taken.
    #[serde(default)]
    dated: bool,
}

struct Found {
    file: String,
    size: u64,
    modified: f64,
}

impl Library {
    /// Every linked folder, oldest first.
    pub fn linked_folders(&self) -> Result<Vec<LinkedFolder>> {
        store::read_or_default(&self.footage_folder().join("folders.json"))
    }

    /// Every linked folder with what the last look found in it.
    pub fn folder_views(&self) -> Result<Vec<FolderView>> {
        let view = |folder: LinkedFolder| {
            let seen = self.seen(&folder.id)?;
            let files = seen.iter().filter(|seen| seen.footage.is_some()).count();
            let state = state(&folder.path);
            Ok(FolderView { folder, state, files, is_cut_off: seen.len() >= MOST_LINKED_FILES })
        };
        self.linked_folders()?.into_iter().map(view).collect()
    }

    /// Makes the files of a folder usable at a level. They stay where they are.
    pub fn link_folder(&self, path: &Path, scope: &str) -> Result<LinkedFolder> {
        if !is_scope(scope) {
            return Err(Error::BadScope);
        }
        let path = self.folder_to_link(path)?;
        let folder = {
            let _turn = self.write_turn();
            let mut all = self.linked_folders()?;
            if let Some(same) = all.iter().find(|folder| folder.path == path && folder.scope == scope) {
                return Ok(same.clone());
            }
            let added = store::now();
            let code = format!("{:x}", Sha256::digest(format!("{}{scope}{added}", path.display())));
            let folder = LinkedFolder {
                id: format!("d-{}", &code[..12]),
                name: free_folder_name(&all, &path),
                path,
                scope: scope.to_owned(),
                added,
            };
            all.push(folder.clone());
            self.save_folders(&all)?;
            folder
        };
        self.scan_folder(&folder)?;
        Ok(folder)
    }

    /// The folder is somewhere else now. Files with the same place in it stay the same files.
    pub fn relink_folder(&self, id: &str, path: &Path) -> Result<LinkedFolder> {
        let path = self.folder_to_link(path)?;
        let folder = self.change_folder(id, |folder| folder.path = path)?;
        self.scan_folder(&folder)?;
        Ok(folder)
    }

    /// Moves a folder to another level.
    pub fn move_folder(&self, id: &str, scope: &str) -> Result<LinkedFolder> {
        if !is_scope(scope) {
            return Err(Error::BadScope);
        }
        self.change_folder(id, |folder| folder.scope = scope.to_owned())
    }

    /// Forgets a folder. Nothing in it is touched.
    pub fn unlink_folder(&self, id: &str) -> Result<()> {
        let _turn = self.write_turn();
        let mut all = self.linked_folders()?;
        if !all.iter().any(|folder| folder.id == id) {
            return Ok(());
        }
        all.retain(|folder| folder.id != id);
        self.save_folders(&all)?;
        for seen in self.seen(id)? {
            if let Some(footage) = &seen.footage {
                remove_if_there(&self.footage_thumbnail(footage))?;
            }
        }
        remove_if_there(&self.seen_file(id))
    }

    /// Looks for new, changed and removed files in every linked folder. True: something is different.
    pub fn scan_folders(&self) -> Result<bool> {
        let mut changed = false;
        for folder in self.linked_folders()? {
            changed |= self.scan_folder(&folder)?;
        }
        Ok(changed)
    }

    /// Files in folders that can be read now.
    pub(crate) fn linked_footage(&self) -> Result<Vec<Footage>> {
        let mut found = Vec::new();
        for folder in self.linked_folders()? {
            if state(&folder.path) != FolderState::Ready {
                continue;
            }
            let files = self.seen(&folder.id)?.into_iter().filter_map(|seen| seen.footage);
            found.extend(files.map(|footage| Footage { scope: folder.scope.clone(), ..footage }));
        }
        Ok(found)
    }

    /// A project or video is gone: the folders linked for it move up to every project.
    pub(crate) fn release_folders(&self, scope: &str) -> Result<()> {
        let mut all = self.linked_folders()?;
        if !all.iter().any(|folder| folder.scope == scope) {
            return Ok(());
        }
        let everywhere: Vec<PathBuf> =
            all.iter().filter(|folder| folder.scope == EVERYWHERE).map(|folder| folder.path.clone()).collect();
        all.retain(|folder| folder.scope != scope || !everywhere.contains(&folder.path));
        for folder in all.iter_mut().filter(|folder| folder.scope == scope) {
            folder.scope = EVERYWHERE.to_owned();
        }
        self.save_folders(&all)
    }

    /// The real place of a folder. The whole disk, the home folder and the app's own files are not for linking.
    fn folder_to_link(&self, path: &Path) -> Result<PathBuf> {
        let path = dunce::canonicalize(path).map_err(|_| Error::NoSuchFolder)?;
        if !path.is_dir() {
            return Err(Error::NoSuchFolder);
        }
        let own = dunce::canonicalize(&self.user).unwrap_or_else(|_| self.user.clone());
        let home = std::env::home_dir().and_then(|home| dunce::canonicalize(home).ok());
        let is_too_wide = path.parent().is_none()
            || home.is_some_and(|home| home.starts_with(&path))
            || own.starts_with(&path)
            || path.starts_with(&own);
        if is_too_wide { Err(Error::FolderTooWide) } else { Ok(path) }
    }

    fn change_folder(&self, id: &str, change: impl FnOnce(&mut LinkedFolder)) -> Result<LinkedFolder> {
        let _turn = self.write_turn();
        let mut all = self.linked_folders()?;
        let folder = all.iter_mut().find(|folder| folder.id == id).ok_or(Error::NoSuchFolder)?;
        change(folder);
        let folder = folder.clone();
        self.save_folders(&all)?;
        Ok(folder)
    }

    fn scan_folder(&self, folder: &LinkedFolder) -> Result<bool> {
        if state(&folder.path) != FolderState::Ready {
            return Ok(false);
        }
        let mut found = Vec::new();
        find(&folder.path, "", 0, &mut found);
        found.sort_by(|a, b| a.file.cmp(&b.file));
        let before = self.seen(&folder.id)?;
        let is_same = |found: &Found, seen: &Seen| {
            seen.dated
                && seen.file == found.file
                && seen.size == found.size
                && (seen.modified - found.modified).abs() < 0.001
        };
        if before.len() == found.len() && found.iter().zip(&before).all(|(found, seen)| is_same(found, seen)) {
            return Ok(false);
        }
        let new: Vec<&Found> = found.iter().filter(|found| !before.iter().any(|seen| is_same(found, seen))).collect();
        // opening files takes a while, so nobody waits for it
        let read = read(folder, &new);

        let _turn = self.write_turn();
        if !self.linked_folders()?.iter().any(|other| other.id == folder.id && other.path == folder.path) {
            // it was removed or chosen again meanwhile
            return Ok(false);
        }
        let mut names = self.stored_footage()?;
        for other in self.linked_folders()?.iter().filter(|other| other.id != folder.id) {
            names.extend(self.seen(&other.id)?.into_iter().filter_map(|seen| seen.footage));
        }
        for footage in &mut names {
            // a name stays the same when a folder moves to another level
            footage.scope = EVERYWHERE.to_owned();
        }
        let mut seen = Vec::new();
        for found in found {
            let old = before.iter().find(|seen| seen.file == found.file);
            if let Some(same) = old.filter(|seen| is_same(&found, seen)) {
                names.extend(same.footage.clone());
                seen.push(same.clone());
                continue;
            }
            let footage = read.iter().find(|(file, _)| *file == found.file).and_then(|(_, footage)| footage.clone());
            let footage = footage.map(|mut footage| {
                let known = old.and_then(|seen| seen.footage.as_ref());
                let name = file_name(&found.file);
                footage.name =
                    known.map_or_else(|| free_name(&names, &name, EVERYWHERE, None), |known| known.name.clone());
                footage
            });
            if let Some(footage) = &footage {
                remove_if_there(&self.footage_thumbnail(footage))?;
            }
            names.extend(footage.clone());
            seen.push(Seen { modified: found.modified, size: found.size, file: found.file, footage, dated: true });
        }
        store::write_json(&self.seen_file(&folder.id), &seen)?;
        Ok(true)
    }

    fn seen_file(&self, id: &str) -> PathBuf {
        self.footage_folder().join("folders").join(format!("{id}.json"))
    }

    fn seen(&self, id: &str) -> Result<Vec<Seen>> {
        store::read_or_default(&self.seen_file(id))
    }

    fn save_folders(&self, all: &[LinkedFolder]) -> Result<()> {
        store::write_json(&self.footage_folder().join("folders.json"), &all)
    }
}

fn state(path: &Path) -> FolderState {
    match fs::read_dir(path) {
        Ok(_) => FolderState::Ready,
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => FolderState::Denied,
        Err(_) => FolderState::Missing,
    }
}

fn file_name(file: &str) -> String {
    limit(&plain(file.rsplit('/').next().unwrap_or(file)), 120)
}

/// Media files in a folder and the folders in it. Links are not followed, so nothing outside is read.
fn find(folder: &Path, place: &str, depth: usize, found: &mut Vec<Found>) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    let mut entries: Vec<fs::DirEntry> = entries.flatten().collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        if found.len() >= MOST_LINKED_FILES {
            return;
        }
        // a name that is not text could not be written down
        let (Ok(name), Ok(kind)) = (entry.file_name().into_string(), entry.file_type()) else { continue };
        let simple = key(&name);
        if name.starts_with('.') || PRIVATE_NAMES.iter().any(|private| simple.contains(private)) {
            continue;
        }
        let file = format!("{place}{name}");
        if kind.is_dir() {
            if depth < DEEPEST && !CLOSED_FOLDERS.iter().any(|closed| simple.ends_with(closed)) {
                find(&entry.path(), &format!("{file}/"), depth + 1, found);
            }
        } else if kind.is_file() && FootageKind::of(&name).is_some() {
            let Ok(about) = entry.metadata() else { continue };
            if !(1..=MAX_FOOTAGE_BYTES).contains(&about.len()) {
                continue;
            }
            let modified = about.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
            found.push(Found { file, size: about.len(), modified: modified.map_or(0.0, |time| time.as_secs_f64()) });
        }
    }
}

/// Opens files to see what is in them, a few at a time.
fn read(folder: &LinkedFolder, files: &[&Found]) -> Vec<(String, Option<Footage>)> {
    let (next, done) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
    thread::scope(|threads| {
        for _ in 0..READERS.min(files.len()) {
            threads.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let footage = describe(folder, file);
                    done.lock().unwrap_or_else(PoisonError::into_inner).push((file.file.clone(), footage));
                }
            });
        }
    });
    done.into_inner().unwrap_or_else(PoisonError::into_inner)
}

fn describe(folder: &LinkedFolder, found: &Found) -> Option<Footage> {
    let kind = FootageKind::of(&found.file)?;
    let info = probe::probe(&folder.path.join(&found.file));
    if !kind.can_use(&info) {
        return None;
    }
    let code = format!("{:x}", Sha256::digest(format!("{}/{}", folder.id, found.file)));
    let mut footage = Footage {
        id: format!("f-{}", &code[..12]),
        name: String::new(),
        kind,
        scope: folder.scope.clone(),
        file: found.file.clone(),
        size: found.size,
        added: found.modified,
        credit: String::new(),
        source: String::new(),
        folder: folder.id.clone(),
        seconds: None,
        sound: None,
        width: None,
        height: None,
        taken: None,
    };
    // the place in the folder, because `2026-03 Da Lat/IMG_1.jpg` can say more than the name
    footage.name.clone_from(&found.file);
    footage.measure(&info, &folder.path.join(&found.file));
    Some(footage)
}

fn free_folder_name(all: &[LinkedFolder], path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    // an @ would end the name when it is typed
    let name = Some(limit(&plain(&name.replace(['@', '#'], " ")), 80)).filter(|name| !name.is_empty());
    let name = name.unwrap_or_else(|| "Folder".to_owned());
    let taken = |name: &str| all.iter().any(|folder| key(&folder.name) == key(name));
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.clone()).chain(numbered).find(|name| !taken(name)).unwrap_or(name)
}
