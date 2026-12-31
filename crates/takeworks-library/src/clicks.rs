//! Where somebody clicked in a recording of a screen. The list lies next to the file: `Demo.mp4.clicks.json`.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::{Footage, FootageKind, Library};

/// The largest list that is read, in bytes.
const LARGEST: u64 = 4 << 20;
/// The most clicks that are used.
const MOST: usize = 10_000;

/// One click.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FootageClick {
    /// Seconds from the start of the file.
    pub time: f64,
    /// Where, from 0 at the left to 1 at the right.
    pub x: f64,
    /// The same from the top.
    pub y: f64,
}

/// Where the list of a file is.
pub(crate) fn beside(file: &Path) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".clicks.json");
    name.into()
}

impl Library {
    /// The clicks in a recording, in order. Empty for a file that has no list, or one that cannot be read.
    pub fn footage_clicks(&self, footage: &Footage) -> Vec<FootageClick> {
        if footage.kind == FootageKind::Video { read(&beside(&self.footage_file(footage))) } else { Vec::new() }
    }
}

fn read(list: &Path) -> Vec<FootageClick> {
    if !fs::metadata(list).is_ok_and(|about| about.is_file() && about.len() <= LARGEST) {
        return Vec::new();
    }
    let mut clicks: Vec<FootageClick> =
        fs::read(list).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
    let is_seen = |place: f64| (0.0..=1.0).contains(&place);
    clicks.retain(|click| click.time.is_finite() && click.time >= 0.0 && is_seen(click.x) && is_seen(click.y));
    clicks.sort_by(|a, b| a.time.total_cmp(&b.time));
    clicks.truncate(MOST);
    clicks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_read_in_order_and_nothing_wrong_is_used() {
        let folder = tempfile::tempdir().unwrap();
        let file = beside(&folder.path().join("Demo.mp4"));
        assert!(file.ends_with("Demo.mp4.clicks.json") && read(&file).is_empty());
        let list = r#"[{"time": 4, "x": 0.5, "y": 0.25, "button": "left"}, {"time": 1.5, "x": 0, "y": 1},
            {"time": 2, "x": 1.2, "y": 0.5}, {"time": -1, "x": 0.5, "y": 0.5}]"#;
        fs::write(&file, list).unwrap();
        let times: Vec<f64> = read(&file).iter().map(|click| click.time).collect();
        assert_eq!(times, [1.5, 4.0]);
        fs::write(&file, "not a list").unwrap();
        assert!(read(&file).is_empty());
    }
}
