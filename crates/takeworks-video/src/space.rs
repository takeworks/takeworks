//! How much room a folder takes.

use std::{fs, path::Path};

/// Bytes the files in a folder take on the disk. Links are not followed, and a file that cannot be
/// read counts as nothing.
pub fn folder_bytes(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let size = |entry: fs::DirEntry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => folder_bytes(&entry.path()),
        Ok(_) => entry.metadata().map_or(0, |details| on_disk(&details)),
        Err(_) => 0,
    };
    entries.map(size).sum()
}

#[cfg(unix)]
fn on_disk(details: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::blocks(details) * 512
}

#[cfg(not(unix))]
fn on_disk(details: &fs::Metadata) -> u64 {
    details.len()
}
