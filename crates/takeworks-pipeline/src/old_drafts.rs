//! Unfinished files with the names they had before December 2026, which nothing writes or clears any more.
//!
//! A program that was stopped in the middle leaves one behind. They are cleared when the app starts. This file and
//! what calls it may go after June 2027.

use std::{fs, path::Path};

/// How the names end, by folder of a video. `*` stands for every folder in it. What a video keeps is never here.
const IN_A_VIDEO: [(&str, &[&str]); 4] = [
    ("", &["goi.tam", "quay.tam", "soi.tam", "so.tam", "nho.tam", "nghe.tam.m4a"]),
    ("build", &[".tam.wav", "tho.wav"]),
    ("build/*", &["goc.tam.mp4"]),
    ("web", &[".tam", ".xin-chup", ".da-chup", ".xin-goi", ".da-goi"]),
];

/// Clears what is left in the folder of one video.
pub(crate) fn clear(video: &Path) {
    for (place, endings) in IN_A_VIDEO {
        match place.strip_suffix("/*") {
            Some(parent) => inside(&video.join(parent)).for_each(|folder| clear_folder(&folder, endings)),
            None => clear_folder(&video.join(place), endings),
        }
    }
}

/// Clears what is left in the user's library and beside the settings.
pub fn clear_old_drafts(library: &Path, settings: &Path) {
    clear_folder(library, &[".hoc"]);
    // it may hold a key
    clear_folder(settings, &["mcp.tam"]);
}

fn clear_folder(folder: &Path, endings: &[&str]) {
    for file in inside(folder) {
        let is_old = file.file_name().is_some_and(|name| {
            let name = name.to_string_lossy();
            endings.iter().any(|ending| name.ends_with(ending))
        });
        if !is_old {
            continue;
        }
        // a link is taken away, not followed
        let is_folder = fs::symlink_metadata(&file).is_ok_and(|about| about.is_dir());
        let cleared = if is_folder { fs::remove_dir_all(&file) } else { fs::remove_file(&file) };
        if let Err(e) = cleared {
            takeworks_video::diagnostic!("could not clear {}: {e}", file.display());
        }
    }
}

fn inside(folder: &Path) -> impl Iterator<Item = std::path::PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_drafts_go_and_everything_else_stays() {
        let home = tempfile::tempdir().unwrap();
        let old = [
            "goi.tam/web/a.html",
            "quay.tam/12/p0.mp4",
            "soi.tam/s-m00.jpg",
            "nghe.tam.m4a",
            "build/clip-a@150.7.tam.wav",
            "build/tho.wav",
            "build/goc-0/goc.tam.mp4",
            "web/.xin-chup",
            "web/.da-goi.tam",
            "web/timeline.json.tam",
        ];
        let kept = [
            "data.json",
            "nghe.m4a",
            "soi/s-m00.jpg",
            "soi/soi.json",
            "build/mix.wav",
            "build/goc-0/goc.mp4",
            "build/goc-0/nghe.wav",
            "web/index.html",
            "web/.tw-in",
            "web/anh/viec.tam",
            "export.part/1/p0.mp4",
        ];
        for file in old.iter().chain(&kept) {
            let file = home.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        clear(home.path());
        for file in old {
            assert!(!home.path().join(file).exists(), "{file}");
        }
        assert!(!home.path().join("goi.tam").exists());
        for file in kept {
            assert!(home.path().join(file).is_file(), "{file}");
        }
        clear(&home.path().join("nothing"));
    }

    #[test]
    fn the_library_and_the_settings_keep_what_is_theirs() {
        let home = tempfile::tempdir().unwrap();
        for file in ["library/.hoc/work-1/a", "library/nhac/a.m4a", "settings/mcp.tam", "settings/mcp.json"] {
            let file = home.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        clear_old_drafts(&home.path().join("library"), &home.path().join("settings"));
        assert!(!home.path().join("library/.hoc").exists() && !home.path().join("settings/mcp.tam").exists());
        assert!(home.path().join("library/nhac/a.m4a").is_file() && home.path().join("settings/mcp.json").is_file());
    }
}
