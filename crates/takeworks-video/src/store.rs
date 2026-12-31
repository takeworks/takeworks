//! The folder with every video.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde_json::Value;

use crate::{Result, Video, old_names};

/// Name of the file that describes a video.
const VIDEO_FILE: &str = "app.json";

/// Field of the file: its folder has the names of files that this version uses.
pub const NAMES: &str = "names";

/// Reads and writes videos.
#[derive(Debug, Clone)]
pub struct Videos {
    root: PathBuf,
}

impl Videos {
    /// `root` has one folder for each video.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// The folder with every video.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder of one video. An id that is not a plain folder name gives a folder that never exists.
    pub fn folder(&self, id: &str) -> PathBuf {
        let plain = !id.is_empty() && !id.starts_with('.') && !id.contains(['/', '\\', ':', '\0']);
        self.root.join(if plain { id } else { ".no-such-video" })
    }

    /// The folder with the page of a video.
    pub fn web(&self, id: &str) -> PathBuf {
        self.folder(id).join("web")
    }

    /// The page of a video, if it was drawn.
    pub fn page(&self, id: &str) -> Option<String> {
        read_text(&self.web(id).join("index.html"))
    }

    /// Reads one video.
    pub fn read(&self, id: &str) -> Result<Video> {
        read(&self.folder(id), id)
    }

    /// Writes one video. The old file is replaced once the new one is complete.
    pub fn write(&self, video: &Video) -> Result<()> {
        let file = self.folder(&video.id).join(VIDEO_FILE);
        let temporary = file.with_extension("tmp");
        let mut about = video.to_json()?;
        about[NAMES] = 1.into();
        fs::write(&temporary, serde_json::to_vec_pretty(&about)?)?;
        Ok(fs::rename(temporary, file)?)
    }

    /// The id of every video.
    pub fn ids(&self) -> Vec<String> {
        let folders = fs::read_dir(&self.root).into_iter().flatten().flatten();
        let videos = folders.filter(|folder| folder.path().join(VIDEO_FILE).is_file());
        videos.filter_map(|folder| folder.file_name().into_string().ok()).collect()
    }

    /// The videos changed last, newest first, out of at most `count` files. Damaged ones are left out.
    pub fn latest(&self, count: usize) -> Vec<Video> {
        let mut found: Vec<(SystemTime, String)> = fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let changed = fs::metadata(entry.path().join(VIDEO_FILE)).ok()?.modified().ok()?;
                Some((changed, entry.file_name().into_string().ok()?))
            })
            .collect();
        found.sort_by_key(|(changed, _)| std::cmp::Reverse(*changed));
        found.iter().take(count).filter_map(|(_, id)| self.read(id).ok()).collect()
    }
}

fn read(folder: &Path, id: &str) -> Result<Video> {
    let mut file: Value = serde_json::from_slice(&fs::read(folder.join(VIDEO_FILE))?)?;
    old_names::translate(&mut file);
    if let Some(file) = file.as_object_mut() {
        file.shift_remove(NAMES);
    }
    let mut video: Video = serde_json::from_value(file)?;
    // a copied folder is its own video
    id.clone_into(&mut video.id);
    Ok(video)
}

/// A text file, with unreadable bytes replaced. `None` when there is no such file.
fn read_text(path: &Path) -> Option<String> {
    match fs::read(path) {
        Ok(bytes) => Some(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => {
            crate::diagnostic!("could not read a page: {e}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_fields_are_saved_for_older_versions() {
        let home = tempfile::tempdir().unwrap();
        let videos = Videos::new(home.path());
        fs::create_dir(home.path().join("v-a")).unwrap();
        let video = Video { id: "v-a".into(), ..Video::default() };
        videos.write(&video).unwrap();
        let saved: Value =
            serde_json::from_slice(&fs::read(home.path().join("v-a").join(VIDEO_FILE)).unwrap()).unwrap();
        assert_eq!((&saved["mode"], &saved["messages"]), (&"together".into(), &Value::Array(Vec::new())));
        assert!(saved.as_object().unwrap().contains_key("waiting") && saved.get("music").is_none());
        assert_eq!(videos.read("v-a").unwrap(), video);
    }
}
