//! Photographs a public page the user named, for a video about it.

use std::{path::Path, time::Duration};

use serde_json::{Value, json};
use tokio::time::sleep;

use crate::{Error, browser::Browser};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 800;

/// Writes `1.jpg` and further down the page, and returns what the page says and looks like.
pub async fn photograph(address: &str, out: &Path) -> Result<Value, Error> {
    tokio::fs::create_dir_all(out).await?;
    let browser = Browser::open(None).await?;
    let result = look(&browser, address, out).await;
    browser.close().await;
    result
}

async fn look(browser: &Browser, address: &str, out: &Path) -> Result<Value, Error> {
    let page = browser.page(WIDTH, HEIGHT, "").await?;
    match page.go(address, Duration::from_secs(22)).await {
        Ok(()) | Err(Error::Slow) => {} // a page that keeps loading is photographed as it is
        Err(e) => return Err(e),
    }
    sleep(Duration::from_millis(1800)).await;
    let mut found = page.run(include_str!("read_website.js"), json!({})).await?;
    let screen = f64::from(HEIGHT);
    let tall = found["height"].as_f64().unwrap_or(screen);
    let count = ((tall / screen).ceil() as usize).clamp(1, 5);
    let mut shots = Vec::new();
    for i in 0..count {
        let y = if count == 1 { 0.0 } else { (tall - screen) * i as f64 / (count - 1) as f64 };
        page.run("scrollTo({top:y,behavior:'instant'})", json!({"y": y})).await?;
        sleep(Duration::from_millis(if i == 0 { 300 } else { 1100 })).await; // sections often fade in on scroll
        let name = format!("{}.jpg", i + 1);
        tokio::fs::write(out.join(&name), page.screen(90).await?).await?;
        shots.push(name);
    }
    found["shots"] = json!(shots);
    Ok(found)
}
