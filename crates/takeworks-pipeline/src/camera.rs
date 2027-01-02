//! Takes pictures of a page with the program that also records it: a small Swift program on a Mac,
//! `takeworks-frames` elsewhere.

use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

use takeworks_programs::{Run, Stop, arguments};
use takeworks_video::Frame;

use crate::{Error, Result};

/// Where the program is.
#[derive(Debug, Clone)]
pub struct Camera {
    /// Programs that ship with the app.
    pub tools: PathBuf,
    /// The folder with the script that checks a page. The Swift sources are in it when the app runs from source.
    pub sources: PathBuf,
}

impl Camera {
    /// The program that photographs and records pages. `None` when this computer cannot.
    pub fn program(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        self.find("recorder", stop)
    }

    /// Whether the program that photographs pages is ready to run.
    pub fn is_here(&self) -> bool {
        let compiled = || self.sources.join("mac/recorder").is_file();
        self.ready("recorder").is_some() || cfg!(target_os = "macos") && compiled()
    }

    /// The program that photographs a website.
    pub(crate) fn website_program(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        self.find("website", stop)
    }

    /// The program that finds faces and reads text in a video. It needs macOS.
    pub(crate) fn face_finder(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        if cfg!(windows) { Ok(None) } else { self.find("faces", stop) }
    }

    /// The program that finds the largest face and the text in a video. It needs macOS.
    pub(crate) fn largest_face_finder(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        if cfg!(windows) { Ok(None) } else { self.find("largest-face", stop) }
    }

    /// The program that tells the speaker from what is behind them. It needs macOS.
    pub(crate) fn speaker_finder(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        if cfg!(windows) { Ok(None) } else { self.find("speaker", stop) }
    }

    /// Whether this computer can record its screen. It needs macOS so far.
    pub fn can_record_screen(&self) -> bool {
        let name = "record-screen";
        cfg!(target_os = "macos")
            && (self.ready(name).is_some() || self.sources.join(format!("mac/{name}.swift")).is_file())
    }

    /// The program that records the screen.
    pub fn screen_recorder(&self, stop: &Stop) -> Result<Option<PathBuf>> {
        if self.can_record_screen() { self.find("record-screen", stop) } else { Ok(None) }
    }

    /// One of the programs, as it ships with the app.
    fn ready(&self, name: &str) -> Option<PathBuf> {
        if cfg!(windows) {
            // one program does the work of all
            let set = std::env::var_os("TAKEWORKS_FRAMES").filter(|path| !path.is_empty()).map(PathBuf::from);
            let beside = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("takeworks-frames.exe")));
            let shipped = self.tools.join("takeworks-frames.exe");
            return frames_program(set, &shipped, beside, &|program| program.is_file());
        }
        let program = self.tools.join("mac").join(name);
        Some(program).filter(|program| program.is_file())
    }

    /// One of the programs, compiled first when the app runs from source.
    fn find(&self, name: &str, stop: &Stop) -> Result<Option<PathBuf>> {
        let ready = self.ready(name);
        if ready.is_some() || cfg!(windows) {
            return Ok(ready);
        }
        let (source, program) = (self.sources.join(format!("mac/{name}.swift")), self.sources.join("mac").join(name));
        let Ok(changed) = fs::metadata(&source).and_then(|about| about.modified()) else { return Ok(None) };
        if fs::metadata(&program).and_then(|about| about.modified()).is_ok_and(|compiled| compiled >= changed) {
            return Ok(Some(program));
        }
        // under another name first: a second run never sees half a program
        let fresh = program.with_extension(std::process::id().to_string());
        let words = arguments!["-O", "-swift-version", "5", source, "-o", &fresh];
        if let Err(e) = Run::new("swiftc", words).wait(stop) {
            return if matches!(e, takeworks_programs::Error::NotStarted { .. }) { Ok(None) } else { Err(e.into()) };
        }
        fs::rename(&fresh, &program)?;
        Ok(Some(program))
    }

    /// What the program finds in its environment. `keeps_clear`: words stay away from the buttons of the apps.
    pub(crate) fn settings(&self, frame: Frame, keeps_clear: bool) -> Vec<(String, String)> {
        let check = self.sources.join("page-check.js").to_string_lossy().into_owned();
        let mut settings =
            vec![("TAKEWORKS_FRAME_SIZE".to_owned(), frame.size()), ("TAKEWORKS_PAGE_CHECK".to_owned(), check)];
        if keeps_clear {
            settings.push(("TAKEWORKS_KEEP_CLEAR".to_owned(), "1".to_owned()));
        }
        settings.extend(std::env::var("TAKEWORKS_BROWSER").ok().map(|path| ("TAKEWORKS_BROWSER".to_owned(), path)));
        settings
    }

    /// A picture of the page in `web`, which plays for `seconds`, at the second `at`. `folder` is for the files
    /// of the program.
    pub fn picture(
        &self,
        web: &Path,
        frame: Frame,
        (seconds, at): (u32, u32),
        folder: &Path,
        stop: &Stop,
    ) -> Result<PathBuf> {
        let program = self.program(stop)?.ok_or(Error::NoCamera)?;
        let words = arguments!["inspect", web, folder, seconds.to_string(), at.to_string()];
        let settings = self.settings(frame, false);
        Run::new(program, words).environment(settings).patience(Duration::from_secs(120)).wait(stop)?;
        Ok(folder.join("s-m00.jpg"))
    }
}

/// The program that captures frames on Windows: the path from the environment when it is there, else the one that
/// ships with the app, else the one next to the app. A stale path in the environment never hides the others.
fn frames_program(
    set: Option<PathBuf>,
    shipped: &Path,
    beside: Option<PathBuf>,
    is_file: &dyn Fn(&Path) -> bool,
) -> Option<PathBuf> {
    [set, Some(shipped.to_path_buf()), beside].into_iter().flatten().find(|program| is_file(program))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_frames_path_does_not_hide_the_shipped_program() {
        let shipped = Path::new("/app/tools/takeworks-frames.exe");
        let beside = Some(PathBuf::from("/app/takeworks-frames.exe"));
        let stale = Some(PathBuf::from("/old/takeworks-frames.exe"));
        assert_eq!(
            frames_program(stale.clone(), shipped, beside.clone(), &|program| program == shipped),
            Some(shipped.to_path_buf())
        );
        assert_eq!(
            frames_program(stale, shipped, beside.clone(), &|program| program
                == Path::new("/old/takeworks-frames.exe")),
            Some(PathBuf::from("/old/takeworks-frames.exe")),
            "a path that is there is used"
        );
        assert_eq!(
            frames_program(None, shipped, beside.clone(), &|program| Some(program.to_path_buf()) == beside),
            beside
        );
        assert_eq!(frames_program(None, shipped, beside, &|_| false), None);
    }
}
