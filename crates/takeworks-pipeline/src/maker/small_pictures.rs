//! The small pictures of the scenes, in the list and on the timeline, are taken again after a change by hand. That
//! waits until nobody clicks any more and nothing else runs, and only pictures that look different are replaced.

use std::{
    fs,
    path::Path,
    sync::{PoisonError, atomic::Ordering},
    time::{Duration, Instant, SystemTime},
};

use sha2::{Digest, Sha256};
use takeworks_programs::{Run, arguments};
use takeworks_video::{Scene, Video};

use super::{Maker, check::remove_folder, scenes::has_scenes};
use crate::{Error, Result, work::busy};

/// How long nothing may have changed. A person tries several colours in a row.
const QUIET: Duration = if cfg!(test) { Duration::from_millis(20) } else { Duration::from_millis(1500) };
/// How often it looks whether something else runs.
const LOOK: Duration = if cfg!(test) { Duration::from_millis(5) } else { Duration::from_millis(300) };

/// Where the page is photographed for each scene: the same moments as when it was checked, to the last digit, or
/// every picture would look different.
fn moments(video: &Video) -> String {
    let scenes = &video.scenes;
    let of = |(i, scene): (usize, &Scene)| {
        let next = scenes.get(i + 1).map_or(scene.b, |next| next.a);
        (video.duration - 0.05).min(scene.a + (next - scene.a) * 0.6).to_string()
    };
    scenes.iter().enumerate().map(of).collect::<Vec<_>>().join(",")
}

impl Maker {
    /// Soon there are new ones.
    pub(super) fn renew_small_pictures(&self) {
        let production = &self.production;
        *production.last_edit.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        if production.is_renewing.swap(true, Ordering::AcqRel) {
            return; // whoever waits already sees the new time
        }
        let maker = self.clone();
        tokio::spawn(async move {
            let seen = maker.renew_when_quiet().await.unwrap_or_else(|e| {
                takeworks_video::diagnostic!("no new small pictures: {e}");
                maker.last_edit()
            });
            maker.production.is_renewing.store(false, Ordering::Release);
            if maker.last_edit() != seen {
                maker.renew_small_pictures(); // changed in the last moment
            }
        });
    }

    /// The same when the video is opened and was closed before they were made.
    pub(super) fn renew_old_small_pictures(&self) {
        let (folder, page) = (self.production.folder().join("shots"), self.production.web().join("index.html"));
        let time =
            |file: &Path| fs::metadata(file).and_then(|about| about.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let is_old = self.production.read(|video| {
            let changed = time(&page);
            video.new_edits && video.scenes.iter().any(|scene| time(&folder.join(&scene.picture)) < changed)
        });
        if is_old {
            self.renew_small_pictures();
        }
    }

    fn last_edit(&self) -> Option<Instant> {
        *self.production.last_edit.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the computer has something better to do: any video that is made, or files and captions of this one.
    fn is_anybody_working(&self) -> bool {
        self.desk.productions.is_busy()
            || self.production.is_copying.iter().any(|lane| lane.load(Ordering::Relaxed))
            || self.production.read(|video| video.package.as_ref().is_some_and(|package| package.st == "running"))
    }

    /// Answers which edit the pictures show.
    async fn renew_when_quiet(&self) -> Result<Option<Instant>> {
        loop {
            let last = self.last_edit();
            let quiet = last.map_or(QUIET, |last| last.elapsed());
            if quiet < QUIET {
                tokio::time::sleep(QUIET - quiet).await;
                continue;
            }
            // work on the scenes ends with new photos of its own
            let is_wanted = |video: &Video| video.new_edits && has_scenes(video) && video.review.is_none();
            if !self.production.read(is_wanted) {
                return Ok(last);
            }
            if self.is_anybody_working() {
                tokio::time::sleep(LOOK).await;
                continue;
            }
            let others = async {
                while !self.is_anybody_working() {
                    tokio::time::sleep(LOOK).await;
                }
            };
            // leaving it stops the camera
            let is_done = tokio::select! {
                done = self.take_small_pictures() => done?,
                () = others => false,
            };
            if is_done {
                return Ok(last);
            }
        }
    }

    /// False when the video changed meanwhile.
    async fn take_small_pictures(&self) -> Result<bool> {
        let (camera, folder, video) = (self.desk.camera.clone(), self.production.folder(), self.video());
        let work = folder.join("small.part");
        let (count, settings, moments) = (video.scenes.len(), camera.settings(video.frame(), false), moments(&video));
        let (web, to, seconds) = (folder.join("web"), work.clone(), video.duration.to_string());
        let photos = busy(move |stop| {
            let Some(program) = camera.program(stop)? else { return Ok(Vec::new()) };
            remove_folder(&to)?;
            let words = arguments!["photos", web, &to, seconds, moments];
            Run::new(program, words).environment(settings).patience(Duration::from_secs(120)).wait(stop)?;
            let photos = (0..count).map(|i| fs::read(to.join(format!("s-m{i:02}.jpg"))));
            let photos = photos.collect::<std::io::Result<Vec<_>>>().map_err(|e| Error::NoPhotos(e.to_string()));
            remove_folder(&to)?;
            photos
        })
        .await;
        remove_folder(&work)?;
        let photos = photos?;
        let shots = folder.join("shots");
        let (mut old, mut names) = (Vec::new(), Vec::new());
        for (i, (scene, photo)) in video.scenes.iter().zip(&photos).enumerate() {
            let file = shots.join(&scene.picture);
            if fs::read(&file).is_ok_and(|there| there == *photo) {
                // it is known now that this one is right
                let _ = fs::File::options().write(true).open(&file).and_then(|f| f.set_modified(SystemTime::now()));
                continue;
            }
            // another name, so that no window shows the one it remembers
            let name = format!("s-c{i:02}-{:.8}.jpg", format!("{:x}", Sha256::digest(photo)));
            fs::write(shots.join(&name), photo)?;
            names.push((i, name));
            old.push(file);
        }
        if names.is_empty() {
            return Ok(true);
        }
        let is_same = |now: &Video| {
            (&now.manual_edits, now.version, &now.scenes) == (&video.manual_edits, video.version, &video.scenes)
        };
        if self.is_anybody_working() || !self.production.read(is_same) {
            for (_, name) in names {
                let _ = fs::remove_file(shots.join(name));
            }
            return Ok(false);
        }
        self.production.change(|video| {
            for (i, name) in names {
                if let Some(scene) = video.scenes.get_mut(i) {
                    scene.picture = name;
                }
            }
        });
        for file in old {
            let _ = fs::remove_file(file);
        }
        Ok(true)
    }
}
