//! JSON files that are replaced in one step, so a crash never leaves half a file.

use std::{fs, io, path::Path, time};

use serde::{Serialize, de::DeserializeOwned};

use crate::Result;

/// The file's content, or the default when it does not exist. A damaged file is an error:
/// treating it as empty would let the next save wipe what the user had.
pub(crate) fn read_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    match fs::read(path) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    write(path, &serde_json::to_vec_pretty(value)?)
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    Ok(fs::rename(&temporary, path)?)
}

/// Seconds since 1970.
pub(crate) fn now() -> f64 {
    time::SystemTime::now().duration_since(time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}
