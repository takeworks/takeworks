//! Content-addressed cache for rendered film parts.
//!
//! Each rendered part of a [`crate::Film`] is keyed by its exact ffmpeg command arguments,
//! output format parameters, and fast fingerprints of every referenced input file. Cache files
//! are written atomically (temp file -> rename) and pruned so disk usage stays bounded.

use std::{
    collections::HashSet,
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    process,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use sha2::{Digest, Sha256};

use crate::{Result, Size};

/// Cache schema version; bump whenever part encoding or key layout changes.
const CACHE_VERSION: &str = "tw-part-cache-v1";
/// Bytes hashed from both the start and the end of each input file.
const FINGERPRINT_CHUNK: usize = 64 * 1024;
/// Default cap on unused cached parts: 512 MiB.
pub const DEFAULT_MAX_CACHE_BYTES: u64 = 512 * 1024 * 1024;
/// Default maximum age for unused cached parts: 7 days.
pub const DEFAULT_MAX_CACHE_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Stale incomplete temp files older than this are removed during pruning.
const STALE_PART_AGE: Duration = Duration::from_secs(600);

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Bounds kept by [`prune`] on unused part-cache files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheLimits {
    /// Maximum total bytes kept in the cache directory after a render.
    pub max_bytes: u64,
    /// Unused cached parts older than this are evicted.
    pub max_age: Duration,
}

impl Default for CacheLimits {
    fn default() -> Self {
        Self { max_bytes: DEFAULT_MAX_CACHE_BYTES, max_age: DEFAULT_MAX_CACHE_AGE }
    }
}

/// Summary of how many film parts were reused from cache vs freshly encoded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderStats {
    /// Total parts in the rendered film.
    pub total_parts: usize,
    /// Parts satisfied directly from the part cache.
    pub cached_parts: usize,
    /// Parts freshly encoded via `ffmpeg`.
    pub rendered_parts: usize,
}

/// Fast, deterministic fingerprint of an input file: name, size, mtime, and SHA-256 of head + tail chunks.
pub(crate) fn input_fingerprint(path: &Path) -> Result<String> {
    let meta = fs::metadata(path)?;
    let len = meta.len();
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or((0_u64, 0_u32), |d| (d.as_secs(), d.subsec_nanos()));

    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    hasher.update(name.as_bytes());
    hasher.update([0]);
    hasher.update(len.to_le_bytes());
    hasher.update(mtime.0.to_le_bytes());
    hasher.update(mtime.1.to_le_bytes());

    let mut buf = vec![0_u8; FINGERPRINT_CHUNK];
    if len <= (FINGERPRINT_CHUNK as u64) * 2 {
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    } else {
        let head = read_up_to(&mut file, &mut buf)?;
        hasher.update(&buf[..head]);
        file.seek(SeekFrom::End(-(FINGERPRINT_CHUNK as i64)))?;
        let tail = read_up_to(&mut file, &mut buf)?;
        hasher.update(&buf[..tail]);
    }
    Ok(hex(&hasher.finalize()))
}

fn read_up_to(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

/// Deterministic SHA-256 key covering output parameters, full ffmpeg args, and input file fingerprints.
pub(crate) fn part_cache_key(size: Size, length: u32, words: &[OsString], inputs: &[&Path]) -> Result<String> {
    let mut hasher = Sha256::new();
    hasher.update(CACHE_VERSION.as_bytes());
    hasher.update([0]);
    hasher.update(size.width.to_le_bytes());
    hasher.update(size.height.to_le_bytes());
    hasher.update(length.to_le_bytes());
    hasher.update(30_u32.to_le_bytes()); // FPS

    hasher.update((words.len() as u64).to_le_bytes());
    for word in words {
        let text = word.to_string_lossy();
        hasher.update((text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
        hasher.update([0]);
    }

    // Deduplicate input paths while preserving deterministic order.
    let mut seen = HashSet::new();
    for path in inputs {
        if !seen.insert(*path) {
            continue;
        }
        let fp = input_fingerprint(path)?;
        let path_str = path.to_string_lossy();
        hasher.update((path_str.len() as u64).to_le_bytes());
        hasher.update(path_str.as_bytes());
        hasher.update([0]);
        hasher.update(fp.as_bytes());
        hasher.update([0]);
    }

    Ok(hex(&hasher.finalize()))
}

/// Unique temporary path inside `cache_dir` for atomic write -> rename.
pub(crate) fn atomic_temp_path(cache_dir: &Path, key: &str) -> PathBuf {
    let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    cache_dir.join(format!("{key}.{}.{seq}.part.mp4", process::id()))
}

/// Hard-links a cached part into the concat work folder, falling back to a file copy if across volumes.
pub(crate) fn link_or_copy(src: &Path, dst: &Path) -> io::Result<()> {
    if dst.exists() {
        let _ = fs::remove_file(dst);
    }
    match fs::hard_link(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => fs::copy(src, dst).map(drop),
    }
}

/// Updates the modification time of a hit cache entry so LRU eviction keeps recently used parts.
pub(crate) fn touch(path: &Path) {
    if let Ok(file) = fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// Cleans stale partial temp files and evicts oldest unused cached parts beyond `limits`.
pub(crate) fn prune(cache_dir: &Path, keep: &HashSet<String>, limits: CacheLimits) {
    let Ok(entries) = fs::read_dir(cache_dir) else { return };
    let now = SystemTime::now();
    let mut total_bytes: u64 = 0;
    let mut unused: Vec<(SystemTime, u64, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        let age = now.duration_since(mtime).unwrap_or_default();

        if name.ends_with(".part.mp4") {
            if age > STALE_PART_AGE {
                let _ = fs::remove_file(&path);
            }
            continue;
        }

        let Some(stem) = name.strip_suffix(".mp4") else { continue };
        if !is_cache_key(stem) {
            continue;
        }
        if keep.contains(stem) {
            total_bytes = total_bytes.saturating_add(meta.len());
            continue;
        }
        if age > limits.max_age {
            let _ = fs::remove_file(&path);
            continue;
        }
        total_bytes = total_bytes.saturating_add(meta.len());
        unused.push((mtime, meta.len(), path));
    }

    if total_bytes <= limits.max_bytes {
        return;
    }
    // Evict oldest unused files first until total size fits within max_bytes.
    unused.sort_by_key(|(mtime, _, _)| *mtime);
    for (_, size, path) in unused {
        if total_bytes <= limits.max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(size);
        }
    }
}

fn is_cache_key(stem: &str) -> bool {
    stem.len() == 64 && stem.bytes().all(|b| b.is_ascii_hexdigit())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_changes_on_content_mutation() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("clip.mp4");
        fs::write(&file, vec![1_u8; 200_000]).unwrap();
        let mtime = fs::metadata(&file).unwrap().modified().unwrap();
        let fp1 = input_fingerprint(&file).unwrap();

        // Mutate the very last byte while keeping identical size AND restoring identical mtime.
        let mut data = vec![1_u8; 200_000];
        *data.last_mut().unwrap() = 2;
        fs::write(&file, data).unwrap();
        File::options().write(true).open(&file).unwrap().set_modified(mtime).unwrap();

        let fp2 = input_fingerprint(&file).unwrap();
        assert_ne!(fp1, fp2, "tail byte change must bust fingerprint even with same size and mtime");
    }

    #[test]
    fn prune_evicts_oldest_unused_and_keeps_active_keys() {
        let dir = tempfile::tempdir().unwrap();
        let key_keep = "a".repeat(64);
        let key_old = "b".repeat(64);
        let key_new = "c".repeat(64);

        let write = |name: &str, size: usize, age_secs: u64| {
            let path = dir.path().join(name);
            fs::write(&path, vec![0_u8; size]).unwrap();
            let when = SystemTime::now() - Duration::from_secs(age_secs);
            File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
            path
        };

        let p_keep = write(&format!("{key_keep}.mp4"), 100, 500);
        let p_old = write(&format!("{key_old}.mp4"), 100, 300);
        let p_new = write(&format!("{key_new}.mp4"), 100, 10);
        let p_stale_part = write("dead.1.0.part.mp4", 50, 900);

        let keep = HashSet::from([key_keep]);
        prune(dir.path(), &keep, CacheLimits { max_bytes: 200, max_age: Duration::from_secs(3600) });

        assert!(p_keep.is_file(), "active key must be kept");
        assert!(p_new.is_file(), "newer unused key fits within 200 bytes");
        assert!(!p_old.exists(), "oldest unused key must be evicted");
        assert!(!p_stale_part.exists(), "stale partial file must be cleaned");
    }
}
