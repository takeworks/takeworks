//! Where an exported MP4 goes, and which copy to open.

use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::{Error, Result, Video, Videos};

/// Folder inside a video that holds the MP4 under a readable name.
const READABLE: &str = "export";

/// Checks the place the user chose: a full path to an `.mp4` in a folder that exists.
pub fn check_target(path: &str) -> Result<()> {
    let file = Path::new(path);
    let is_mp4 = file.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4"));
    if !file.is_absolute() || !is_mp4 || path.contains('\0') {
        return Err(Error::BadTarget);
    }
    if file.parent().is_some_and(Path::is_dir) { Ok(()) } else { Err(Error::NoTargetFolder) }
}

/// Copies next to the target first, so a failed copy never leaves half a file or loses the old one.
pub fn save_copy(from: &Path, to: &Path) -> Result<()> {
    let folder = to.parent().unwrap_or(Path::new("/"));
    let stem = stem_of(to);
    let random = uuid::Uuid::new_v4().simple().to_string();
    let partial = folder.join(format!(".{stem}.{}.part", &random[..8]));
    fs::copy(from, &partial).and_then(|_| fs::rename(&partial, to)).map_err(|reason| {
        let _ = fs::remove_file(&partial);
        Error::NotSaved { folder: folder.to_owned(), reason }
    })
}

/// Removes what [`save_copy`] leaves next to this file when the app is killed in the middle of it.
pub fn remove_partial_copies(to: &Path) {
    let start = format!(".{}.", stem_of(to));
    for file in to.parent().and_then(|folder| fs::read_dir(folder).ok()).into_iter().flatten().flatten() {
        let name = file.file_name().to_string_lossy().into_owned();
        let random = name.strip_prefix(&start).and_then(|name| name.strip_suffix(".part"));
        if random.is_some_and(|random| random.len() == 8 && random.bytes().all(|b| b.is_ascii_hexdigit())) {
            let _ = fs::remove_file(file.path());
        }
    }
}

fn stem_of(file: &Path) -> String {
    file.file_stem().unwrap_or_default().to_string_lossy().chars().take(60).collect()
}

/// The file to open: the user's copy when it is still there, else the app's own under a readable name.
pub fn file_to_open(videos: &Videos, video: &Video) -> Option<PathBuf> {
    if let Some(saved) = video.saved.as_ref().map(PathBuf::from).filter(|file| file.is_file()) {
        return Some(saved);
    }
    let own = videos.folder(&video.id).join(format!("{}.mp4", video.id));
    if !own.is_file() {
        return None;
    }
    let readable = videos.folder(&video.id).join(READABLE).join(format!("{}.mp4", file_name(&video.name)));
    Some(if link(&own, &readable).is_ok() { readable } else { own })
}

fn link(own: &Path, readable: &Path) -> std::io::Result<()> {
    if let Some(folder) = readable.parent() {
        fs::create_dir_all(folder)?;
    }
    if same_file::is_same_file(own, readable).unwrap_or(false) {
        return Ok(());
    }
    if fs::symlink_metadata(readable).is_ok() {
        fs::remove_file(readable)?;
    }
    fs::hard_link(own, readable)
}

/// A title without the characters file names cannot have.
fn file_name(title: &str) -> String {
    let odd = |c: char| matches!(c, '/' | '\\' | ':') || c.is_ascii_control() && c != '\x7f';
    let name: String = title.chars().map(|c| if odd(c) { ' ' } else { c }).collect();
    let name: String = name.trim_matches(['.', ' ']).chars().take(80).collect();
    let name = name.trim();
    if name.is_empty() { "video".to_owned() } else { name.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_are_checked() {
        let folder = tempfile::tempdir().unwrap();
        let inside = |name: &str| folder.path().join(name).to_string_lossy().into_owned();
        assert!(check_target(&inside("a.MP4")).is_ok());
        for bad in ["a.mp4", &inside("a.mov"), &inside("a\0.mp4"), ""] {
            assert!(matches!(check_target(bad), Err(Error::BadTarget)), "{bad:?}");
        }
        assert!(matches!(check_target(&inside("gone/a.mp4")), Err(Error::NoTargetFolder)));
    }

    #[test]
    fn a_failed_copy_keeps_the_old_file() {
        let folder = tempfile::tempdir().unwrap();
        let (new, target) = (folder.path().join("new"), folder.path().join("a.mp4"));
        fs::write(&target, "old").unwrap();
        assert!(save_copy(&new, &target).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "old");
        fs::write(&new, "new").unwrap();
        save_copy(&new, &target).unwrap();
        assert_eq!(fs::read_to_string(&target).unwrap(), "new");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2, "no partial file stays behind");
    }

    #[test]
    fn opens_the_saved_copy_else_a_readable_name() {
        let folder = tempfile::tempdir().unwrap();
        let videos = Videos::new(folder.path());
        let mut video = Video { id: "v-1".into(), name: "../a/b: c.".into(), ..Video::default() };
        assert_eq!(file_to_open(&videos, &video), None);
        fs::create_dir(folder.path().join("v-1")).unwrap();
        fs::write(folder.path().join("v-1/v-1.mp4"), "one").unwrap();
        let readable = folder.path().join("v-1/export/a b  c.mp4");
        assert_eq!(file_to_open(&videos, &video), Some(readable.clone()));
        // a new export replaces the file, so the old link must not be opened
        fs::remove_file(folder.path().join("v-1/v-1.mp4")).unwrap();
        fs::write(folder.path().join("v-1/v-1.mp4"), "two").unwrap();
        file_to_open(&videos, &video);
        assert_eq!(fs::read_to_string(readable).unwrap(), "two");
        let saved = folder.path().join("mine.mp4");
        fs::write(&saved, "mine").unwrap();
        video.saved = Some(saved.to_string_lossy().into_owned());
        assert_eq!(file_to_open(&videos, &video), Some(saved));
    }
}
