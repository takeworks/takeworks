//! What the user installs from the app: the voices and the models for hearing. `packs.json` says where each file comes
//! from, how large it is, and its checksum.

use std::{
    collections::HashMap,
    fs, io,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, PoisonError},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Something the user can install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Item {
    /// The small models that hear English and Vietnamese.
    Transcribe,
    /// The model that hears English better, and about a hundred other languages.
    TranscribeLarge,
    /// The English voice.
    English,
    /// The Vietnamese voice.
    Vietnamese,
}

/// The files of an item.
#[derive(Debug, Deserialize)]
pub struct Pack {
    /// Its folder.
    pub(crate) folder: String,
    pub(crate) downloads: Vec<Download>,
}

/// One file to fetch.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Download {
    pub url: String,
    pub size: u64,
    pub sha256: String,
    #[serde(flatten)]
    pub gives: Gives,
}

/// What a download is good for.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum Gives {
    /// It is the file itself.
    File { file: PathBuf },
    /// It is an archive that holds files among others we do not need.
    Files { holds: Vec<Held> },
}

/// A file in an archive.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct Held {
    /// Its name in the archive. It is also its place in a Python folder of an older install.
    pub inside: String,
    pub file: PathBuf,
    pub size: u64,
    pub sha256: String,
}

impl Download {
    /// Whether everything it gives is in the folder already.
    pub fn is_here(&self, folder: &Path) -> bool {
        let is_here = |file: &Path, size| fs::metadata(folder.join(file)).is_ok_and(|about| about.len() == size);
        match &self.gives {
            Gives::File { file } => is_here(file, self.size),
            Gives::Files { holds } => holds.iter().all(|held| is_here(&held.file, held.size)),
        }
    }
}

/// Written into a folder once its voice has read a test.
pub(crate) const TESTED: &str = "tested";

static ALL: LazyLock<HashMap<Item, Pack>> =
    LazyLock::new(|| serde_json::from_str(include_str!("packs.json")).expect("packs.json ships with the program"));

/// Where the files are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The folder with the models.
    pub models: PathBuf,
    /// The folder with the dictionaries.
    pub language: PathBuf,
}

/// The installed items.
#[derive(Debug)]
pub struct Packs {
    folder: PathBuf,
    /// A folder where the project was developed before. It may hold the Vietnamese voice and the large model for hearing.
    workshop: Option<PathBuf>,
    adopting: Mutex<()>,
}

impl Packs {
    /// Items live in `folder`.
    pub fn new(folder: PathBuf, workshop: Option<PathBuf>) -> Self {
        Self { folder, workshop, adopting: Mutex::new(()) }
    }

    /// The folder of everything installed.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub(crate) fn pack(item: Item) -> &'static Pack {
        &ALL[&item]
    }

    pub(crate) fn home(&self, item: Item) -> PathBuf {
        self.folder.join(&Self::pack(item).folder)
    }

    /// The downloads that are still missing.
    pub(crate) fn missing(&self, item: Item) -> Vec<&'static Download> {
        let home = self.home(item);
        Self::pack(item).downloads.iter().filter(|download| !download.is_here(&home)).collect()
    }

    /// Bytes still to fetch.
    pub fn size(&self, item: Item) -> u64 {
        self.missing(item).iter().map(|download| download.size).sum()
    }

    /// Whether an install was begun and not finished.
    pub fn is_begun(&self, item: Item) -> bool {
        let home = self.home(item);
        Self::pack(item).downloads.iter().any(|download| download.is_here(&home) || part_of(&home, download).exists())
    }

    /// Whether the item can be used.
    pub fn has(&self, item: Item) -> bool {
        match item {
            Item::Transcribe => self.missing(item).is_empty(),
            Item::TranscribeLarge => {
                let workshop = self.workshop.iter().map(|folder| folder.join(".cache/whisper"));
                let model =
                    |folder: PathBuf| Self::pack(item).downloads.iter().all(|download| download.is_here(&folder));
                std::iter::once(self.home(item)).chain(workshop).any(model)
            }
            Item::English | Item::Vietnamese => self.voice(item).is_some(),
        }
    }

    /// The files of a voice. A voice an older version installed gets its dictionaries out of its Python folder first.
    pub fn voice(&self, item: Item) -> Option<Installed> {
        let home = self.home(item);
        let tested = home.join(TESTED).is_file();
        // the older install in the workshop has no mark, and only the Vietnamese voice
        let workshop = self.workshop.as_ref().filter(|_| item == Item::Vietnamese && !tested);
        let (models, python) = match workshop {
            Some(workshop) => (workshop.join(".cache/vieneu"), workshop.join(".venv-vieneu")),
            None if tested => (home.join("models"), home.join("python")),
            None => return None,
        };
        let _one = self.adopting.lock().unwrap_or_else(PoisonError::into_inner);
        let mut language = None;
        for download in &Self::pack(item).downloads {
            match &download.gives {
                Gives::File { file } => {
                    let file = models.join(file.strip_prefix("models").unwrap_or(file));
                    fs::metadata(file).ok().filter(|about| about.len() == download.size)?;
                }
                Gives::Files { holds } => {
                    if !download.is_here(&home) {
                        adopt(&python, holds, &home).ok()?;
                    }
                    language = holds.first().and_then(|held| held.file.parent()).map(|folder| home.join(folder));
                }
            }
        }
        Some(Installed { models, language: language? })
    }
}

/// Where a download collects until it is complete.
pub(crate) fn part_of(home: &Path, download: &Download) -> PathBuf {
    let name = match &download.gives {
        Gives::File { file } => file.as_os_str().to_owned(),
        Gives::Files { .. } => download.url.rsplit('/').next().unwrap_or_default().into(),
    };
    let mut name = name;
    name.push(".part");
    home.join(name)
}

/// Copies data files out of the Python folder of an older install.
fn adopt(python: &Path, files: &[Held], home: &Path) -> io::Result<()> {
    let missing = || io::Error::from(io::ErrorKind::NotFound);
    // lib/python3.12/site-packages on a Mac, Lib/site-packages on Windows
    let versions = fs::read_dir(python.join("lib")).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut places = versions.chain([python.join("Lib")]).map(|folder| folder.join("site-packages"));
    let packages = places.find(|folder| folder.is_dir()).ok_or_else(missing)?;
    for held in files {
        let content = fs::read(packages.join(&held.inside))?;
        if format!("{:x}", Sha256::digest(&content)) != held.sha256 {
            return Err(missing());
        }
        save(&home.join(&held.file), &content)?;
    }
    Ok(())
}

/// Writes a file in one step.
pub(crate) fn save(file: &Path, content: &[u8]) -> io::Result<()> {
    let folder = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut fresh = tempfile::NamedTempFile::new_in(folder)?;
    io::Write::write_all(&mut fresh, content)?;
    fresh.persist(file).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_download_is_complete_and_checked() {
        for (item, pack) in ALL.iter() {
            assert!(!pack.downloads.is_empty(), "{item:?}");
            for download in &pack.downloads {
                assert!(download.url.starts_with("https://") && download.size > 0, "{}", download.url);
                assert_eq!(download.sha256.len(), 64, "{}", download.url);
                // the large model for hearing is checked by its sum alone
                assert!(
                    !download.url.contains("/main/") || *item == Item::TranscribeLarge,
                    "{} may change",
                    download.url
                );
            }
        }
    }

    #[test]
    fn an_item_is_missing_until_its_files_and_its_mark_are_there() {
        let folder = tempfile::tempdir().unwrap();
        let packs = Packs::new(folder.path().to_owned(), None);
        assert!(!packs.has(Item::English) && !packs.is_begun(Item::English) && !packs.has(Item::Transcribe));
        assert!(packs.size(Item::English) > 300_000_000);
        let home = packs.home(Item::English);
        for download in &Packs::pack(Item::English).downloads {
            let files: Vec<(&Path, u64)> = match &download.gives {
                Gives::File { file } => vec![(file, download.size)],
                Gives::Files { holds } => holds.iter().map(|held| (held.file.as_path(), held.size)).collect(),
            };
            for (file, size) in files {
                let file = home.join(file);
                fs::create_dir_all(file.parent().unwrap()).unwrap();
                // a hole takes no space on the disk
                fs::File::create(file).unwrap().set_len(size).unwrap();
            }
        }
        assert!(!packs.has(Item::English) && packs.is_begun(Item::English));
        assert_eq!(packs.size(Item::English), 0);
        fs::write(home.join(TESTED), "1").unwrap();
        let installed = packs.voice(Item::English).unwrap();
        assert_eq!((installed.models, installed.language), (home.join("models"), home.join("english")));
    }
}
