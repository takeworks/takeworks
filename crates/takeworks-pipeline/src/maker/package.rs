//! The folder with everything another video editor needs. It is made next to other work: the user may go on
//! talking to the agent.

use takeworks_media::{Package, PackageLanguage, PackageScene, Size, Stop};
use takeworks_video::{Language, StepName};

use super::{Maker, scenes::has_scenes};
use crate::{Error, Result, production::json_of};

impl Maker {
    /// Starts to make the folder.
    pub(super) fn start_package(&self) -> Result<()> {
        if self.production.is_running() {
            return Err(Error::AgentAtWork);
        }
        self.production.change(|video| {
            if !video.steps.is_done(StepName::Export) {
                return Err(Error::ExportFirst);
            }
            if has_scenes(video) && video.timeline.known().is_some_and(|timeline| !timeline.is_as_drawn()) {
                return Err(Error::Refused(
                    "This folder can only be made of the video as it was drawn, without your cuts",
                ));
            }
            if video.package.as_ref().is_some_and(|package| package.st == "running") {
                return Err(Error::PackageRunning);
            }
            video.package = Some(takeworks_video::Package {
                st: "running".into(),
                version: video.version,
                jobs: "Preparing".into(),
                ..takeworks_video::Package::default()
            });
            Ok(())
        })?;
        let maker = self.clone();
        tokio::spawn(async move {
            let made = tokio::select! {
                made = maker.make_package() => Some(made),
                () = maker.production.stop_package.notified() => None,
            };
            if let Err(e) = maker.remove_footage_frames() {
                takeworks_video::diagnostic!("{}: {e}", maker.production.id());
            }
            maker.production.change(|video| {
                let Some(package) = &mut video.package else { return };
                match made {
                    None => (package.st, package.jobs) = (String::new(), String::new()),
                    Some(Ok(())) => (package.st, package.jobs) = ("done".into(), String::new()),
                    Some(Err(e)) => (package.st, package.jobs) = ("failed".into(), crate::text::cut(&e.told(), 300)),
                }
            });
        });
        Ok(())
    }

    fn package_step(&self, line: &str) {
        self.production.change(|video| {
            if let Some(package) = &mut video.package {
                line.clone_into(&mut package.jobs);
            }
        });
    }

    async fn make_package(&self) -> Result<()> {
        let video = self.video();
        if video.is_cut {
            self.package_step("Extracting frames from the original");
            self.split_footage().await?;
        }
        let (maker, folder, language) = (self.clone(), self.production.folder(), self.app_language());
        let packaged = crate::work::busy(move |stop: &Stop| {
            let camera = &maker.desk.camera;
            let frame = video.frame();
            let package = Package {
                video: folder,
                id: video.id.clone(),
                name: video.name.clone(),
                duration: video.duration,
                frame: Size { width: frame.width, height: frame.height },
                scenes: video.scenes.iter().map(|s| PackageScene { start: s.a, name: s.name.clone() }).collect(),
                language: match language {
                    Language::English => PackageLanguage::English,
                    Language::Vietnamese => PackageLanguage::Vietnamese,
                },
                recorder: camera.program(stop)?.ok_or(Error::NoCamera)?,
                recorder_settings: camera.settings(frame, video.has_safe_zone()),
            };
            Ok(package.write(stop, &|line| maker.package_step(line))?)
        })
        .await?;
        self.production.change(|video| {
            let Some(package) = &mut video.package else { return };
            // the interface also shows how many parts there are, and how large it is
            if let serde_json::Value::Object(mut packaged) = json_of(packaged) {
                package.folder = packaged.remove("folder").and_then(|folder| folder.as_str().map(str::to_owned));
                package.other.extend(packaged);
            }
        });
        Ok(())
    }
}
