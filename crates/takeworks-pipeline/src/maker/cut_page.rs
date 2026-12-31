//! The page of a cut: its captions, its look, and the way back to the page before a look.

use std::{fs, path::PathBuf};

use serde_json::{Value, json};
use takeworks_cut::{Loudness, fit_words};
use takeworks_library::Template;
use takeworks_page::{
    CAPTION_FONTS, CutPage,
    captions::CaptionStyle,
    copy_fonts, edits, keep_typed_captions,
    looks::{self, Look, TextChange},
    restyle, retime,
};
use takeworks_sound::Wav;
use takeworks_video::{Video, json::spaced};

use super::{
    Maker,
    voice::{copy_folder, read_json, write_times},
};
use crate::{Result, work::busy};

/// What a page with a look has in it.
const LOOK: &str = "<!--tw-look-->";
/// The field with what there was before the look.
const BEFORE: &str = "before_look";

/// The files of one cut.
struct Files {
    folder: PathBuf,
    /// The folder with `page` and `fonts`.
    assets: PathBuf,
    templates: Vec<Template>,
}

impl Files {
    fn web(&self) -> PathBuf {
        self.folder.join("web")
    }

    fn page(&self) -> PathBuf {
        self.web().join("index.html")
    }

    /// The page from before the look.
    fn kept_page(&self) -> PathBuf {
        self.folder.join("build/before-look.html")
    }

    /// The page there is. Empty when it was not drawn yet.
    fn read(&self) -> String {
        fs::read_to_string(self.page()).unwrap_or_default()
    }

    fn has_look(&self) -> bool {
        self.read().contains(LOOK)
    }

    /// Draws the page. With `only_captions`, whatever else is on it stays. False: that cannot be done.
    fn draw(&self, video: &mut Video, only_captions: bool) -> Result<bool> {
        let pieces: Vec<takeworks_cut::Piece> = read_json(&self.folder.join("build/pieces.json"))?;
        let joins: Vec<usize> = pieces.iter().map(|piece| piece.at).collect();
        let captions = CaptionStyle::of_video(video, &self.templates);
        let look = Look::of_video(video, &self.templates);
        let scripts = self.web().join("kit");
        // a page from an older version may lack what a new one needs
        copy_folder(&self.assets.join("page"), &scripts, &|_| true)?;
        copy_fonts(&[("fonts", "BeVietnamPro-Medium.ttf")], &self.assets, &scripts)?;
        copy_fonts(captions.map(CaptionStyle::fonts).unwrap_or_default(), &self.assets, &scripts)?;
        copy_fonts(look.map(Look::fonts).unwrap_or_default(), &self.assets, &scripts)?;
        let cut = CutPage { video, joins: &joins, captions, look };
        if only_captions && self.page().is_file() {
            let Some(page) = cut.draw_captions_on(&self.read()) else { return Ok(false) };
            fs::write(self.page(), page)?;
            return Ok(true);
        }
        let drawn = cut.draw();
        fs::write(self.page(), drawn.page)?;
        video.narration.get_or_insert_default().key_words = drawn.key_words;
        Ok(true)
    }

    /// Checks when every word is said against the finished voice, for a page that is drawn already: large words an
    /// agent placed at the old times move along. The cut and the voice stay as they are.
    fn check_times(&self, video: &mut Video) -> Result<()> {
        let voice = self.folder.join("build/voice.wav");
        if !voice.is_file() || video.sentences.is_empty() {
            return Ok(());
        }
        let old: Vec<f64> = looks::spoken(video).iter().map(|word| word.start).collect();
        let sound = Wav::read(&voice)?;
        if !fit_words(&mut video.sentences, &Loudness::of(&sound.samples, sound.channels), video.duration) {
            return Ok(());
        }
        write_times(video, &self.web())?;
        let page = self.read();
        if !page.contains(LOOK)
            && let Some(page) = retime(&page, &old, video)
        {
            fs::write(self.page(), page)?;
        }
        Ok(())
    }

    /// Titles and key words that were typed by hand, or changed on the page by an agent, move into the video, so that
    /// the next look shows them too.
    fn keep_typed_words(&self, video: &mut Video) {
        let page = Some(self.read()).filter(|page| page.contains(LOOK));
        let mut narration = video.narration.clone().unwrap_or_default();
        let key_words = looks::key_words(video, &narration, "");
        for change in looks::text_changes(video, &narration, &key_words, page.as_deref()) {
            match change {
                TextChange::Title { scene, text } => narration.scenes[scene].subheading = text,
                TextChange::Key { word, text } => _ = narration.key_shown.insert(word, text),
            }
        }
        narration.key_words = key_words;
        video.narration = Some(narration);
    }

    /// Draws the video in its look. The page it had before is kept, with the edits made on it.
    fn put_on_look(&self, video: &mut Video) -> Result<()> {
        keep_typed_captions(&self.read(), video);
        self.check_times(video)?;
        if self.has_look() {
            self.keep_typed_words(video);
        } else {
            let page = edits::remove(&self.read());
            let mut narration = video.narration.clone().unwrap_or_default();
            narration.key_words = looks::key_words(video, &narration, &page);
            video.narration = Some(narration);
            fs::write(self.kept_page(), page)?;
            let before = json!({"sign": spaced(&sign(video)), "edits": video.manual_edits});
            video.other.insert(BEFORE.into(), before);
        }
        video.manual_edits.clear();
        video.narration.get_or_insert_default().show_captions = true;
        self.draw(video, false).map(drop)
    }

    /// Back to the page from before the look. When the cut changed since then, the app draws a plain one.
    fn take_off_look(&self, video: &mut Video) -> Result<()> {
        if !self.has_look() {
            return Ok(());
        }
        video.templates.retain(|template| Look::of_template(template, &self.templates).is_none());
        self.keep_typed_words(video);
        let before = video.other.remove(BEFORE).unwrap_or_default();
        keep_typed_captions(&self.read(), video);
        video.manual_edits.clear();
        let was: Value = before["sign"].as_str().and_then(|sign| serde_json::from_str(sign).ok()).unwrap_or_default();
        if !self.kept_page().is_file() || !is_same(&was, &sign(video)) {
            return self.draw(video, false).map(drop);
        }
        fs::copy(self.kept_page(), self.page())?;
        video.manual_edits = serde_json::from_value(before["edits"].clone()).unwrap_or_default();
        Ok(())
    }

    /// Another caption style. False: the page has to be drawn again.
    fn change_captions(&self, video: &mut Video) -> Result<bool> {
        self.take_off_look(video)?;
        keep_typed_captions(&self.read(), video);
        self.check_times(video)?;
        video.narration.get_or_insert_default().show_captions = true;
        self.draw(video, true)
    }

    /// Swaps the captions of a page an agent drew. False: the page moves its captions itself.
    fn swap_captions(&self, video: &mut Video) -> Result<bool> {
        let Some(style) = CaptionStyle::of_video(video, &self.templates) else { return Ok(false) };
        let Some(page) = restyle(&self.read(), video, style) else { return Ok(false) };
        let scripts = self.web().join("kit");
        copy_fonts(style.fonts(), &self.assets, &scripts)?;
        for ((folder, file), name) in CAPTION_FONTS {
            fs::copy(self.assets.join(folder).join(file), scripts.join(name))?;
        }
        fs::write(self.page(), page)?;
        Ok(true)
    }
}

/// What a page depends on: the cut and its times, not the words.
fn sign(video: &Video) -> Value {
    let times: Vec<[f64; 2]> = video.sentences.iter().map(|sentence| [sentence.start, sentence.end]).collect();
    json!([video.duration, times, video.segments, video.aspect])
}

/// Older versions wrote `3` for `3.0`, and `null` for an empty list.
fn is_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| is_same(a, b)),
        (Value::Null, Value::Array(list)) | (Value::Array(list), Value::Null) => list.is_empty(),
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => a == b,
    }
}

impl Maker {
    /// Works on the page, and keeps what that changes in the video.
    async fn with_page<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Files, &mut Video) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (desk, folder, mut video) = (self.desk.clone(), self.production.folder(), self.video());
        let (done, now) = busy(move |_| {
            let files = Files { folder, assets: desk.places.assets.clone(), templates: desk.library.templates()? };
            let done = work(&files, &mut video)?;
            Ok((done, video))
        })
        .await?;
        self.production.change(|video| {
            (video.sentences, video.manual_edits, video.narration) = (now.sentences, now.manual_edits, now.narration);
            video.templates = now.templates;
            match now.other.get(BEFORE) {
                Some(before) => _ = video.other.insert(BEFORE.into(), before.clone()),
                None => _ = video.other.remove(BEFORE),
            }
        });
        Ok(done)
    }

    /// Draws titles and captions over the footage.
    pub(super) async fn draw_cut_page(&self) -> Result<()> {
        self.ensure_picture().await?;
        self.production.step("Adding titles and captions");
        self.with_page(|files, video| files.draw(video, false).map(drop)).await
    }

    pub(super) async fn redraw_in_look(&self) -> Result<()> {
        self.ensure_picture().await?;
        self.production.step("Adding titles and captions");
        self.with_page(|files, video| files.put_on_look(video)).await
    }

    /// False: the whole page has to be drawn again.
    pub(super) async fn change_captions_only(&self) -> Result<bool> {
        self.ensure_picture().await?;
        self.production.step("Adding titles and captions");
        self.with_page(|files, video| files.change_captions(video)).await
    }

    /// Swaps the captions of a drawn page for those of the app. False: there is no style, or the page moves its
    /// captions itself.
    pub(super) async fn swap_drawn_captions(&self) -> Result<bool> {
        self.with_page(|files, video| files.swap_captions(video)).await
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Map;
    use takeworks_library::Library;

    use super::*;

    const FOOTAGE: &str = include_str!("../../../takeworks-page/src/assets/footage.js");
    const CAPTIONS: &str = include_str!("../../../takeworks-page/src/assets/captions.js");
    const LOOKS: &str = include_str!("../../../takeworks-page/src/assets/looks.js");

    fn scripts(page: &str) -> String {
        page.replace("@footage", FOOTAGE).replace("@captions", CAPTIONS).replace("@looks", LOOKS)
    }

    /// Goes through the looks as the Python code did: on, another one with typed words, off, and off after the cut
    /// changed.
    #[test]
    fn looks_go_on_and_off_as_before() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../takeworks-page/tests/fixtures/pages.json")).unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for case in cases["looks"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let home = tempfile::tempdir().unwrap();
            for folder in ["web", "build"] {
                fs::create_dir(home.path().join(folder)).unwrap();
            }
            let library = Library::new(root.join("skills"), home.path().join("library"));
            let files = Files {
                folder: home.path().to_owned(),
                assets: root.join("assets"),
                templates: library.templates().unwrap(),
            };
            fs::write(files.page(), scripts(case["before"].as_str().unwrap())).unwrap();
            fs::write(home.path().join("build/pieces.json"), cases["pieces"].to_string()).unwrap();
            if name != "on" {
                let kept = cases["looks"][0]["kept"].as_str().unwrap();
                fs::write(files.kept_page(), scripts(kept)).unwrap();
            }
            let mut before: Map<String, Value> = cases["base"].as_object().unwrap().clone();
            before.extend(case["video"].as_object().unwrap().clone());
            before.retain(|_, value| !value.is_null());
            let mut expected = before.clone();
            expected.extend(case["after"].as_object().unwrap().clone());
            expected.retain(|_, value| !value.is_null());
            let mut video: Video = serde_json::from_value(before.into()).unwrap();
            let expected: Video = serde_json::from_value(expected.into()).unwrap();

            if case["step"] == "on" { files.put_on_look(&mut video) } else { files.take_off_look(&mut video) }.unwrap();
            assert_eq!(files.read(), scripts(case["page"].as_str().unwrap()), "{name}");
            if let Some(kept) = case["kept"].as_str() {
                assert_eq!(fs::read_to_string(files.kept_page()).unwrap(), scripts(kept), "{name}");
            }
            assert_eq!(video.sentences, expected.sentences, "{name}");
            assert_eq!(video.manual_edits, expected.manual_edits, "{name}");
            assert_eq!(video.narration, expected.narration, "{name}");
            assert_eq!(video.templates, expected.templates, "{name}");
            let sign = |video: &Video| {
                let sign = video.other.get(BEFORE).and_then(|before| before["sign"].as_str().map(str::to_owned));
                sign.map(|sign| serde_json::from_str::<Value>(&sign).unwrap())
            };
            assert!(is_same(&sign(&video).unwrap_or_default(), &sign(&expected).unwrap_or_default()), "{name}");
        }
    }
}
