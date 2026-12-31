//! Replaces the voice of a finished video with a recording of the user, and goes back. The pictures stay: only
//! their times follow the new voice.

use std::{fs, path::Path};

use serde_json::Value;
use takeworks_video::{Message, StepName, Steps, Truthy, Video};

use super::{Maker, reset, voice::read_json};
use crate::{Error, Result};

/// Older voices of a video, each in a folder with a number.
const OLDER: &str = "older-voices";
/// The state of a video that belongs to one voice.
const STATE: &str = "app.json";
/// Everything else that belongs to one voice.
const FILES: [&str; 13] = [
    "video.json",
    "listen.m4a",
    "web/index.html",
    "web/narration.json",
    "build/data.json",
    "build/lines.json",
    "build/voice.wav",
    "build/bed.wav",
    "build/fx.wav",
    "build/pre.wav",
    "build/voice-vang.wav",
    "build/mix.wav",
    "build/effects.json",
];

fn files_in(folder: &Path, fits: impl Fn(&str) -> bool) -> Vec<std::path::PathBuf> {
    let files = fs::read_dir(folder).into_iter().flatten().flatten();
    files.filter(|file| fits(&file.file_name().to_string_lossy())).map(|file| file.path()).collect()
}

fn is_page(name: &str) -> bool {
    name.ends_with(".html")
}

fn is_recording(name: &str) -> bool {
    name.starts_with("recording.")
}

/// Moves files into a folder that is there.
fn move_into(files: Vec<std::path::PathBuf>, folder: &Path) -> Result<()> {
    for file in files {
        fs::rename(&file, folder.join(file.file_name().unwrap_or_default()))?;
    }
    Ok(())
}

fn copy_with_folder(from: &Path, to: &Path) -> Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(from, to)?;
    Ok(())
}

impl Maker {
    /// Why the voice cannot be replaced right now.
    pub fn check_voice_swap(&self) -> Result<()> {
        let is_running = self.production.is_running();
        let has_page = self.has_page();
        let reason = self.production.read(|video| {
            if video.language().is_english() {
                Some("For now, you can only replace the voice in Vietnamese videos")
            } else if is_running {
                Some("The agent is working. Change the voice when it's done")
            } else if video.package.as_ref().is_some_and(|package| package.st == "running") {
                Some("An export package is being made. Wait for it, then replace the voice")
            } else if !video.steps.is_done(StepName::Check) || !has_page {
                Some("You can replace the voice once the video is built")
            } else {
                None
            }
        });
        reason.map_or(Ok(()), |reason| Err(Error::Refused(reason)))
    }

    /// Puts a recording in place of the voice. `name` is what the user calls the file.
    pub fn swap_voice(&self, recording: &Path, name: &str) -> Result<()> {
        let _turn = self.production.command.blocking_lock();
        self.check_voice_swap()?;
        let folder = self.production.folder();
        let older = files_in(&folder.join(OLDER), |name| name.parse::<u32>().is_ok());
        let numbers = older.iter().filter_map(|path| path.file_name()?.to_str()?.parse::<u32>().ok());
        let number = numbers.max().unwrap_or(0) + 1;
        let kept = folder.join(OLDER).join(number.to_string());
        fs::create_dir_all(kept.join("versions"))?;
        super::write_json(&kept.join(STATE), &self.video())?;
        for file in FILES.iter().filter(|file| folder.join(file).is_file()) {
            copy_with_folder(&folder.join(file), &kept.join(file))?;
        }
        // older pages run on the times of the older voice
        move_into(files_in(&folder.join("versions"), is_page), &kept.join("versions"))?;
        move_into(files_in(&folder, is_recording), &kept)?;
        let kind = recording.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        fs::rename(recording, folder.join(format!("recording.{kind}")))?;
        self.production.change(|video| {
            video.source_script.clone_from(&video.script);
            (video.recorded, video.voice_swapped, video.just_replaced) = (true, true, true);
            video.previous_voice = Some(number);
            (video.must_retime, video.must_record_again) = (true, false);
            (video.review, video.waiting) = (None, None);
            video.changed.clear();
            video.steps = Steps::new(StepName::RECORDED);
        });
        let text = format!("Replace the voice with recording {}", crate::text::cut(name, 80));
        self.add_own_message(Message { text, ..Message::default() });
        self.start();
        Ok(())
    }

    /// Goes back to the voice from before the last swap, with its page.
    pub(super) fn restore_voice(&self) -> Result<()> {
        const NONE: Error = Error::Refused("There is no earlier voice");
        let folder = self.production.folder();
        let number = self.production.read(|video| video.previous_voice).ok_or(NONE)?;
        let kept = folder.join(OLDER).join(number.to_string());
        if !kept.join(STATE).is_file() {
            return Err(NONE);
        }
        let before: Value = read_json(&kept.join(STATE))?;
        let before: Video = serde_json::from_value(before).map_err(std::io::Error::other)?;
        for file in FILES {
            if kept.join(file).is_file() {
                copy_with_folder(&kept.join(file), &folder.join(file))?;
            } else if file != "listen.m4a" && folder.join(file).is_file() {
                fs::remove_file(folder.join(file))?;
            }
        }
        let newer = kept.join("newer");
        fs::create_dir_all(&newer)?;
        fs::create_dir_all(folder.join("versions"))?;
        move_into(files_in(&folder.join("versions"), is_page), &newer)?;
        move_into(files_in(&folder, is_recording), &newer)?;
        for page in files_in(&kept.join("versions"), is_page) {
            fs::copy(&page, folder.join("versions").join(page.file_name().unwrap_or_default()))?;
        }
        for recording in files_in(&kept, is_recording) {
            fs::copy(&recording, folder.join(recording.file_name().unwrap_or_default()))?;
        }
        self.production.change(|video| {
            let now = std::mem::replace(video, before);
            (video.id, video.messages, video.revision) = (now.id, now.messages, now.revision);
            video.version = now.version + 1;
            if !now.pictures.is_empty() {
                video.pictures = now.pictures;
            }
            (video.review, video.session, video.mp4, video.package) = (None, None, None, None);
            (video.current, video.editing, video.error) = (None, None, None);
            reset(video, &[StepName::Check, StepName::Export]);
        });
        Ok(())
    }

    /// A message in the name of the user, for something they did with a click.
    pub(super) fn add_own_message(&self, message: Message) {
        self.production.add(Message { from_user: Truthy(true), ..message }, self.app_language());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::production::json_of;

    #[test]
    fn unknown_fields_survive_a_swap() {
        let mut video = Video { id: "a".into(), ..Video::default() };
        video.other.insert("later".into(), 1.into());
        let back: Video = serde_json::from_value(json_of(&video)).unwrap();
        assert_eq!(back, video);
    }
}
