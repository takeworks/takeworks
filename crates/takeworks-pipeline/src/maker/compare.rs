//! Compares every scene before and after a change, so that nothing changes that should not.

use std::{fs, path::Path, time::Duration};

use image::{RgbImage, imageops};
use takeworks_programs::{Run, Stop, arguments};
use takeworks_sound::PageSounds;
use takeworks_video::{Arranged, Locked, Message, Review, Scene};

use super::{
    Maker,
    check::{Shots, photos, remove_folder, seconds},
    voice::copy_folder,
};
use crate::{Error, Result, work::busy};

/// The page before the change, next to the new one.
const BEFORE: &str = "before";
const NOW: &str = "index";
/// Size the photos are compared in.
const SMALL: (u32, u32) = (225, 400);
/// A point counts as changed above this difference of a colour.
const VISIBLE: u8 = 18;
/// A scene counts as changed above this share of its points, in percent.
const ENOUGH: f64 = 0.01;
/// Where a scene is photographed.
const MOMENTS: [f64; 3] = [0.12, 0.5, 0.88];

impl Maker {
    /// Keeps the page as it is now, to compare with later.
    pub(super) fn keep_for_comparison(&self) -> Result<()> {
        self.attach_edits()?;
        let web = self.production.web();
        fs::copy(web.join("index.html"), web.join("before.html"))?;
        Ok(())
    }

    /// Keeps what the timeline shows now, to look at it next to the change. `None`: there is nothing to cut.
    pub(super) fn keep_arranged(&self) -> Result<Option<Arranged>> {
        let Some(timeline) = self.drawn_timeline() else { return Ok(None) };
        // new photos replace the whole folder, so these lie with the clips
        let (photos, clips) = (self.production.folder().join("shots"), self.production.web().join("clips"));
        fs::create_dir_all(&clips)?;
        let mut scenes = self.production.read(|video| video.scenes.clone());
        for scene in &mut scenes {
            let kept = format!("before-{}", scene.picture);
            let photo = photos.join(&scene.picture);
            if photo.is_file() {
                fs::copy(photo, clips.join(&kept))?;
            }
            scene.picture = kept;
        }
        Ok(Some(Arranged { timeline, scenes, ..Arranged::default() }))
    }

    /// Whether the page is the one that was kept.
    pub(super) fn is_page_the_same(&self) -> Result<bool> {
        let web = self.production.web();
        Ok(fs::read(web.join("index.html"))? == fs::read(web.join("before.html"))?)
    }

    /// The scenes that look different now. `None`: this computer cannot tell.
    async fn changed_scenes(&self, scenes: &[Scene]) -> Result<Option<Vec<usize>>> {
        if scenes.is_empty() {
            return Ok(None);
        }
        let (camera, folder, duration) =
            (self.desk.camera.clone(), self.production.folder(), self.production.read(|video| video.duration));
        let settings = camera.settings(self.production.read(|video| video.frame()), false);
        let moments: Vec<f64> = scenes
            .iter()
            .flat_map(|scene| MOMENTS.map(|part| (scene.a + (scene.b - scene.a) * part).min(duration - 0.02)))
            .collect();
        busy(move |stop| {
            let Some(program) = camera.program(stop)? else { return Ok(None) };
            let work = folder.join("compare.part");
            remove_folder(&work)?;
            let shoot = |page: &str| {
                let words = |web: &Path, shots: &Path| {
                    arguments!["inspect", web, shots, duration.to_string(), seconds(&moments)]
                };
                photograph(&folder.join("web"), page, &work, moments.len(), stop, |web, shots, stop| {
                    let run = Run::new(&program, words(web, shots)).environment(settings.clone());
                    run.patience(Duration::from_secs(180)).wait(stop).map(drop)
                })
            };
            let (before, now) = std::thread::scope(|scope| {
                let before = scope.spawn(|| shoot(BEFORE));
                let now = shoot(NOW);
                (before.join().unwrap_or_else(|_| Err(Error::NoPhotos("the camera stopped".into()))), now)
            });
            remove_folder(&work)?;
            let differences: Vec<f64> = before?.iter().zip(&now?).map(|(a, b)| difference(a, b)).collect();
            let scenes = differences.chunks(MOMENTS.len()).enumerate();
            let changed = scenes.filter(|(_, scene)| scene.iter().any(|&difference| difference > ENOUGH));
            Ok(Some(changed.map(|(i, _)| i).collect()))
        })
        .await
    }

    /// Looks at what a change did, scene by scene. A locked scene has to stay as it was: when the agent cannot
    /// do that, the whole change goes. `versions` is how many old versions there were before it.
    pub(super) async fn judge(
        &self,
        message: &Message,
        scenes: &[Scene],
        versions: usize,
        arranged: Option<Arranged>,
    ) -> Result<()> {
        self.production.step("Comparing each scene with the last version");
        let Some(mut changed) = self.changed_scenes(scenes).await? else { return Ok(()) };
        let locked = self
            .production
            .read(|video| (0..scenes.len()).filter(|&i| video.is_locked(&scenes[i].mark())).collect::<Vec<_>>());
        let broken =
            |changed: &[usize]| locked.iter().filter(|i| changed.contains(i)).map(|&i| &scenes[i]).collect::<Vec<_>>();
        if !broken(&changed).is_empty() {
            let list = broken(&changed).into_iter().map(|s| format!("{} (second {:.1} to {:.1})", s.name, s.a, s.b));
            let list = list.collect::<Vec<_>>().join(", ");
            self.production.step("Restoring locked scenes");
            let task = format!(
                "The app compared with before.html: the pictures of these LOCKED scenes changed: {list}. Put them back exactly as in before.html, and keep the changes in other scenes if you can. Photograph again to check."
            );
            self.work_on_page(task, false).await?;
            self.check().await?;
            changed = self.changed_scenes(scenes).await?.unwrap_or_default();
            let still = broken(&changed).iter().map(|scene| scene.name.as_str()).collect::<Vec<_>>().join(", ");
            if !still.is_empty() {
                self.return_to_kept(versions)?;
                self.take_back_agent_step(self.agent_step())?;
                self.check().await?;
                self.say(format!("I dropped this edit because it could not be done without changing a locked scene: {still}. Unlock that scene and message me again if you want it."));
                return Ok(());
            }
        }
        if changed.is_empty() {
            if self.agent_step().is_some() && !self.have_effects_changed()? {
                return Ok(()); // it changed the timeline, and that can be seen
            }
            self.say(if self.have_effects_changed()? {
                "The picture is the same. Only the sound effects changed. Have a listen, and go back one version if you don't like it."
            } else {
                "The scenes look the same as before. The change may be too small to detect, so please take a look."
            });
            return Ok(());
        }
        let only = pointed_at(message, scenes);
        let outside = if only.is_empty() { Vec::new() } else { without(&changed, &only) };
        let scenes: Vec<Locked> = scenes.iter().map(Scene::mark).collect();
        let is_cut = self.is_from_timeline();
        let arranged = arranged.filter(|before| is_cut || !before.timeline.is_as_drawn());
        let review = Review {
            changed,
            outside,
            only,
            before: versions,
            scenes,
            timeline: self.agent_step(),
            arranged,
            ..Review::default()
        };
        self.production.change(|video| video.review = Some(review));
        Ok(())
    }

    fn have_effects_changed(&self) -> Result<bool> {
        let (web, build) = (self.production.web(), self.production.folder().join("build"));
        let catalogue = self.desk.places.sound_effects()?;
        let duration = self.production.read(|video| video.duration);
        let sounds = |page: &str| -> Result<_> {
            let page = fs::read_to_string(web.join(page))?;
            Ok(PageSounds::read(&page, duration, &build, &catalogue).sounds)
        };
        Ok(sounds("index.html")? != sounds("before.html")?)
    }

    /// Goes back to the page from before a change. Versions that were kept during it go away.
    pub(super) fn return_to_kept(&self, versions: usize) -> Result<()> {
        let web = self.production.web();
        fs::copy(web.join("before.html"), web.join("index.html"))?;
        self.drop_versions(versions)?;
        self.forget_page_sound();
        self.production.change(|video| {
            video.version += 1;
            (video.review, video.session) = (None, None);
        });
        Ok(())
    }

    /// Keeps only the first `count` old versions.
    pub(super) fn drop_versions(&self, count: usize) -> Result<()> {
        for page in self.versions().iter().skip(count) {
            fs::remove_file(page)?;
        }
        Ok(())
    }

    /// The times changed. A lock follows the scene with its name, and goes when there is none.
    pub(super) fn move_locks(&self) {
        self.production.change(|video| {
            let locks = std::mem::take(&mut video.locked);
            let nearest = |lock: &Locked| {
                let same = video.scenes.iter().filter(|scene| scene.name == lock.name);
                same.min_by(|a, b| (a.a - lock.a).abs().total_cmp(&(b.a - lock.a).abs())).map(Scene::mark)
            };
            video.locked = locks.iter().filter_map(nearest).collect();
        });
    }

    /// Scenes that moved cannot be compared, so the user has to look at the locked ones.
    pub(super) fn mention_locks(&self) {
        let names = self
            .production
            .read(|video| video.locked.iter().map(|scene| scene.name.clone()).collect::<Vec<_>>().join(", "));
        if !names.is_empty() {
            self.say(format!("The script changed, so scene times moved and I can't compare with the old version. Please check the locked scenes: {names}."));
        }
    }
}

/// Photographs one of the two pages in a folder of its own.
fn photograph(
    web: &Path,
    page: &str,
    work: &Path,
    count: usize,
    stop: &Stop,
    shoot: impl Fn(&Path, &Path, &Stop) -> Result<(), takeworks_programs::Error>,
) -> Result<Vec<RgbImage>> {
    let (copy, shots) = (work.join(page), work.join(format!("o-{page}")));
    let belongs = |name: &str| {
        let is_other = name.starts_with('.') || name.starts_with("see-") || matches!(name, "tw" | "tw.exe");
        !is_other && !name.ends_with(".html") && !name.ends_with(".md")
    };
    copy_folder(web, &copy, &belongs)?;
    fs::copy(web.join(format!("{page}.html")), copy.join("index.html"))?;
    shoot(&copy, &shots, stop).map_err(|e| match e {
        takeworks_programs::Error::Failed { reason, .. } => Error::NoComparison(reason),
        other => other.into(),
    })?;
    if Shots::is_footage_late(&shots)? {
        return Err(Error::NoComparison("the footage did not come in time".into()));
    }
    let taken = photos(&shots, "s-m")?;
    if taken.len() < count {
        return Err(Error::NoComparison("no image came out".into()));
    }
    taken.iter().take(count).map(|photo| small(photo)).collect()
}

fn small(photo: &Path) -> Result<RgbImage> {
    let photo = image::open(photo).map_err(|e| Error::NoComparison(e.to_string()))?.to_rgb8();
    Ok(imageops::thumbnail(&photo, SMALL.0, SMALL.1))
}

/// The share of points that look different, in percent.
fn difference(a: &RgbImage, b: &RgbImage) -> f64 {
    let is_visible =
        |(a, b): &(&image::Rgb<u8>, &image::Rgb<u8>)| a.0.iter().zip(&b.0).any(|(a, b)| a.abs_diff(*b) > VISIBLE);
    let changed = a.pixels().zip(b.pixels()).filter(is_visible).count();
    changed as f64 * 100.0 / f64::from(SMALL.0 * SMALL.1)
}

/// The scenes a message points at, when it says nothing about the others.
fn pointed_at(message: &Message, scenes: &[Scene]) -> Vec<usize> {
    if !message.text.is_empty() || !message.templates.is_empty() || !message.pictures.is_empty() {
        return Vec::new();
    }
    let points = |scene: &Scene| {
        message.notes.iter().any(|note| {
            let end = note.b.filter(|end| *end != 0.0).unwrap_or(note.a + 0.01);
            note.a < scene.b && end > scene.a
        })
    };
    (0..scenes.len()).filter(|&i| points(&scenes[i])).collect()
}

fn without(all: &[usize], some: &[usize]) -> Vec<usize> {
    all.iter().copied().filter(|i| !some.contains(i)).collect()
}

#[cfg(test)]
mod tests {
    use takeworks_video::Note;

    use super::*;

    fn scene(a: f64) -> Scene {
        Scene { name: format!("s{a}"), a, b: a + 2.0, ..Scene::default() }
    }

    #[test]
    fn a_small_visible_change_counts() {
        let mut picture = RgbImage::from_pixel(SMALL.0, SMALL.1, image::Rgb([10, 10, 10]));
        let same = picture.clone();
        assert!(difference(&same, &picture) <= ENOUGH);
        for x in 0..10 {
            picture.put_pixel(x, 0, image::Rgb([10, 28, 10]));
        }
        assert!(difference(&same, &picture) <= ENOUGH, "a faint change");
        for x in 0..10 {
            picture.put_pixel(x, 0, image::Rgb([10, 29, 10]));
        }
        assert!(difference(&same, &picture) > ENOUGH);
    }

    #[test]
    fn notes_point_at_scenes_only_when_nothing_else_is_said() {
        let scenes = [scene(0.0), scene(2.0), scene(4.0)];
        let note = |a, b| Note { a, b, ..Note::default() };
        let mut message = Message { notes: vec![note(1.0, None), note(3.0, Some(4.5))], ..Message::default() };
        assert_eq!(pointed_at(&message, &scenes), [0, 1, 2]);
        message.notes = vec![note(2.0, None)];
        assert_eq!(pointed_at(&message, &scenes), [1]);
        assert_eq!(without(&[0, 1, 2], &[1]), [0, 2]);
        message.text = "everywhere".into();
        assert!(pointed_at(&message, &scenes).is_empty());
    }
}
