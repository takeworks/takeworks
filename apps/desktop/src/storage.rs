//! How much room the videos and the library take, shown in Settings. Reads only: nothing here deletes.
use std::{cmp::Reverse, path::Path};

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_video::folder_bytes;

use crate::folders::Folders;

/// Videos named in the list of large ones.
const LARGEST: usize = 5;

/// The largest videos come first.
pub fn view(folders: &Folders) -> Value {
    #[derive(Deserialize)]
    struct Named {
        name: String,
    }
    let name = |folder: &Path| {
        let bytes = std::fs::read(folder.join("app.json")).ok()?;
        serde_json::from_slice(&bytes).ok().map(|video: Named| video.name)
    };
    let mut videos: Vec<(u64, String, String)> = std::fs::read_dir(&folders.videos)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = name(&entry.path())?;
            Some((folder_bytes(&entry.path()), entry.file_name().into_string().ok()?, name))
        })
        .collect();
    videos.sort_by_key(|(bytes, ..)| Reverse(*bytes));
    json!({
        "videos": videos.iter().map(|(bytes, ..)| bytes).sum::<u64>(),
        "library": folder_bytes(&folders.library),
        "free": crate::system::free_bytes(&folders.videos).unwrap_or_default(),
        "largest": videos.iter().take(LARGEST).map(|(bytes, id, name)| json!({"id": id, "name": name, "bytes": bytes})).collect::<Vec<_>>(),
    })
}

/// Opens the folder with the videos, or the library.
pub fn show(folders: &Folders, which: Option<&str>) {
    crate::system::open_folder(if which == Some("library") { &folders.library } else { &folders.videos });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_videos_and_names_the_largest() {
        let data = tempfile::tempdir().unwrap();
        let folders = Folders::new(data.path(), data.path());
        folders.create().unwrap();
        for (id, bytes) in [("v-a", 10), ("v-b", 90_000), ("not-a-video", 500_000)] {
            std::fs::create_dir(folders.videos.join(id)).unwrap();
            std::fs::write(folders.videos.join(id).join("clip"), vec![1; bytes]).unwrap();
        }
        for id in ["v-a", "v-b"] {
            std::fs::write(folders.videos.join(id).join("app.json"), format!(r#"{{"name": "Video {id}"}}"#)).unwrap();
        }
        let seen = view(&folders);
        assert_eq!(seen["largest"].as_array().unwrap().len(), 2);
        assert_eq!((&seen["largest"][0]["id"], &seen["largest"][0]["name"]), (&json!("v-b"), &json!("Video v-b")));
        assert!(seen["videos"].as_u64().unwrap() >= 90_010 && seen["videos"].as_u64().unwrap() < 500_000);
        assert!(seen["free"].as_u64().unwrap() > 0);
    }
}
