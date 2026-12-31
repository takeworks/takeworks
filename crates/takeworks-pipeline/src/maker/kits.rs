//! Copies the kits an agent draws with next to a page.
//!
//! A page of an older video keeps the kit it was drawn with. `new_names.rs` gave its files the names used here.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value, json};
use takeworks_video::Video;

use super::voice::read_json;
use crate::{Places, Result};

impl Places {
    /// The folder with the sound effects.
    pub(super) fn sounds(&self) -> PathBuf {
        self.kits.join("sounds")
    }

    /// The sound effects that ship with the app.
    pub(super) fn sound_effects(&self) -> Result<takeworks_sound::Catalogue> {
        Ok(takeworks_sound::Catalogue::read(&self.sounds())?)
    }

    /// The paintings with the script that shows them, the words one by one, and a guide for the agent.
    pub(super) fn copy_paintings(&self, video: &Video, pace: &Path, web: &Path) -> Result<()> {
        const FILES: [(&str, &str); 4] = [
            ("paintings.js", "paintings.js"),
            ("PlayfairItalic.ttf", "PlayfairItalic.ttf"),
            ("OFL-playfair.txt", "OFL-playfair.txt"),
            ("BVMedium.ttf", "BVMedium.ttf"),
        ];
        let (kit, target) = (self.kits.join("paintings"), web.join("kit/paintings"));
        let paintings: Map<String, Value> = read_json(&kit.join("catalogue.json"))?;
        // a video that began with the old names of the paintings keeps them: its page and its agent know no others
        let old_name = |painting: &Value| painting["old_name"].as_str().map(str::to_owned);
        let has_old = |painting| old_name(painting).is_some_and(|n| target.join(format!("pictures/{n}.jpg")).is_file());
        let keeps_old = paintings.values().any(has_old);
        let paintings: Vec<(String, &Value, &String)> = paintings
            .iter()
            .map(|(name, about)| (old_name(about).filter(|_| keeps_old).unwrap_or_else(|| name.clone()), about, name))
            .collect();
        for (from, to) in [("pictures", "pictures"), ("grounds", "grounds")] {
            fs::create_dir_all(target.join(to))?;
            for (name, _, file) in &paintings {
                fs::copy(kit.join(from).join(format!("{file}.jpg")), target.join(to).join(format!("{name}.jpg")))?;
            }
        }
        for (from, to) in FILES {
            fs::copy(kit.join(from), target.join(to))?;
        }
        let pace: Value = if pace.is_file() { read_json(pace)? } else { Value::Null };
        let words = json!({"duration": video.duration, "sentence": video.sentences, "pace": pace});
        let size = |painting: &Value| json!({"w": painting["w"], "h": painting["h"], "see": painting["see"]});
        let sizes: Map<String, Value> =
            paintings.iter().map(|(name, painting, _)| (name.clone(), size(painting))).collect();
        fs::write(
            target.join("narration.js"),
            format!("window.NARRATION={words};window.PAINTINGS={}", Value::Object(sizes)),
        )?;
        let mut guide = fs::read_to_string(kit.join("guide.md"))?;
        guide += "## Paintings\n\n| name | what you see | fits |\n|---|---|---|\n";
        for (name, painting, _) in &paintings {
            let about = painting.get("en").unwrap_or(painting);
            let text = |field: &str| about[field].as_str().unwrap_or_default().to_owned();
            guide += &format!("| {name} | {} | {} |\n", text("see"), text("fits"));
        }
        Ok(fs::write(web.join("paintings.md"), guide)?)
    }

    /// Ready-made moving scenes for a product, timed to the narration.
    pub(super) fn copy_launch_kit(&self, video: &Video, web: &Path) -> Result<()> {
        const FROM_PAGE: [&str; 4] =
            ["motion.js", "BeVietnamPro-ExtraBold.ttf", "BeVietnamPro-Medium.ttf", "JetBrainsMono.ttf"];
        let (kit, target) = (self.kits.join("launch"), web.join("kit/launch"));
        fs::create_dir_all(&target)?;
        fs::copy(kit.join("launch.js"), target.join("launch.js"))?;
        fs::copy(kit.join("guide.md"), web.join("launch.md"))?;
        for name in FROM_PAGE {
            fs::copy(self.assets.join("page").join(name), web.join("kit").join(name))?;
        }
        let words = json!({"duration": video.duration, "sentence": video.sentences});
        Ok(fs::write(target.join("data.js"), format!("window.LAUNCH={words}"))?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_keeps_the_names_of_the_paintings_it_began_with() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let places = Places { kits: assets.join("kits"), assets };
        let home = tempfile::tempdir().unwrap();
        for (video, today, other) in [("new", "sower", "nguoi-gieo-hat"), ("old", "nguoi-gieo-hat", "sower")] {
            let web = home.path().join(video);
            fs::create_dir_all(web.join("kit/paintings/pictures")).unwrap();
            if video == "old" {
                fs::write(web.join("kit/paintings/pictures/nguoi-gieo-hat.jpg"), "").unwrap();
            }
            places.copy_paintings(&Video::default(), Path::new("none"), &web).unwrap();
            let is_there = |name: &str| {
                ["pictures", "grounds"]
                    .iter()
                    .all(|k| web.join(format!("kit/paintings/{k}/{name}.jpg")).metadata().is_ok_and(|f| f.len() > 0))
            };
            assert!(is_there(today) && !web.join(format!("kit/paintings/pictures/{other}.jpg")).exists(), "{video}");
            for file in ["kit/paintings/narration.js", "paintings.md"] {
                let text = fs::read_to_string(web.join(file)).unwrap();
                assert!(text.contains(today), "{video} {file}");
            }
            assert!(web.join("kit/paintings/paintings.js").is_file());
        }
    }
}
