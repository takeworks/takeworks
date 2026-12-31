//! Photographs a product's own page, for a video about it.

use std::{path::Path, time::Duration};

use serde_json::Value;

use crate::{Result, Web, program};

/// Photographs a public page into `folder`, which is emptied first, and returns what is on it.
/// `None` when the page is not public or cannot be photographed. `camera` is the program that does it.
pub async fn photograph_site(web: &Web, camera: &Path, url: &str, folder: &Path) -> Result<Option<Value>> {
    if !web.is_public(url).await {
        return Ok(None);
    }
    if folder.exists() {
        tokio::fs::remove_dir_all(folder).await?;
    }
    if let Some(parent) = folder.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let done = program::run(camera, [url.as_ref(), folder.as_os_str()], Duration::from_secs(60)).await?;
    let printed = String::from_utf8_lossy(&done.output);
    let found =
        printed.find('{').filter(|_| done.succeeded).and_then(|start| serde_json::from_str(&printed[start..]).ok());
    let Some(mut found @ Value::Object(_)) = found else { return Ok(None) };
    found["url"] = url.into();
    tokio::fs::write(folder.join("site.json"), format!("{found:#}")).await?;
    Ok(Some(found))
}
