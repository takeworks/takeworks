//! The user's songs. Each one is an `.m4a` file next to a `.json` with its measured beat.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::json;
use unicode_normalization::UnicodeNormalization;

use crate::{
    Error, Library, Result, layout, store,
    text::{limit, slug},
};

/// Beats closer together than this are too fast to cut on, so every second one is used.
const FASTEST_CUTS: f64 = 0.45;

/// A song and its beat. Times are seconds.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    /// File name without the extension.
    pub code: String,
    /// Shown to the user.
    pub name: String,
    /// Title and artist as written in the file, for the credits of a video.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credit: Option<String>,
    /// Length of the song.
    pub duration: f64,
    /// Time between two beats.
    #[serde(rename = "P")]
    pub beat: f64,
    /// Time of the first beat.
    #[serde(rename = "head")]
    pub first_beat: f64,
    /// Beats per minute.
    pub bpm: f64,
    /// The drop a video lands on.
    pub drop_at: f64,
    /// Every drop worth offering.
    pub drop_points: Vec<f64>,
    /// How clear the beat is, from 0 to 1.
    pub clear: f64,
    /// When a video last used it, in seconds since 1970.
    #[serde(rename = "stopped", skip_serializing_if = "Option::is_none")]
    pub last_used: Option<f64>,
}

impl Library {
    /// Where a song's sound file is.
    pub fn track_file(&self, code: &str) -> PathBuf {
        self.user.join(layout::MUSIC).join(format!("{code}.m4a"))
    }

    /// Every song, by code.
    pub fn tracks(&self) -> Result<Vec<Track>> {
        let Ok(folder) = fs::read_dir(self.user.join(layout::MUSIC)) else { return Ok(Vec::new()) };
        let mut paths: Vec<PathBuf> =
            folder.flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
        paths.sort();
        paths
            .iter()
            .map(|path| {
                let mut track: Track = store::read_or_default(path)?;
                track.code = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                Ok(track)
            })
            .collect()
    }

    /// The song with this code.
    pub fn track(&self, code: &str) -> Result<Option<Track>> {
        Ok(self.tracks()?.into_iter().find(|t| t.code == code))
    }

    /// Adds a song that is already an m4a file and measured. `track.name` is the name of the user's
    /// file; its code is chosen here. A song with the same name is replaced.
    pub fn add_track(&self, song: &Path, mut track: Track) -> Result<Track> {
        let name: String = track.name.nfc().collect();
        let name = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy().trim().to_owned();
        track.name = if name.is_empty() { "Bài nhạc".to_owned() } else { limit(&name, 80) };
        let code = limit(&slug(&track.name), 50).trim_matches('-').to_owned();
        track.code = if code.is_empty() { "song".to_owned() } else { code };

        let _turn = self.write_turn();
        let folder = self.user.join(layout::MUSIC);
        fs::create_dir_all(&folder)?;
        let new = folder.join(format!("{}.new.m4a", track.code));
        if let Err(e) = fs::copy(song, &new).and_then(|_| fs::rename(&new, self.track_file(&track.code))) {
            let _ = fs::remove_file(new);
            return Err(e.into());
        }
        store::write_json(&folder.join(format!("{}.json", track.code)), &track)?;
        Ok(track)
    }

    /// Copies a song into the folder of a video, so building the video again gives the same result.
    /// `drop_at`: the drop chosen for this video. Returns the time between two beats that pictures can
    /// be cut on, or `None` when the song is gone.
    pub fn use_track(&self, code: &str, drop_at: Option<f64>, video: &Path) -> Result<Option<f64>> {
        let _turn = self.write_turn();
        let Some(mut track) = self.track(code)? else { return Ok(None) };
        let folder = video.join("music");
        fs::create_dir_all(&folder)?;
        fs::copy(self.track_file(&track.code), folder.join("song.m4a"))?;
        let visible_beat = track.beat * if track.beat >= FASTEST_CUTS { 1.0 } else { 2.0 };
        let mut about = serde_json::to_value(&track)?;
        about["drop_at"] = json!(drop_at.filter(|at| *at > 0.0).unwrap_or(track.drop_at));
        about["U"] = json!(visible_beat);
        store::write_json(&folder.join("song.json"), &about)?;
        track.last_used = Some(store::now());
        store::write_json(&self.user.join(layout::MUSIC).join(format!("{code}.json")), &track)?;
        Ok(Some(visible_beat))
    }

    /// Moves the drop to the beat nearest `time`.
    pub fn set_drop(&self, code: &str, time: f64) -> Result<Track> {
        let _turn = self.write_turn();
        let mut track = self.track(code)?.ok_or(Error::NoSuchTrack)?;
        if !(4.0..=track.duration - 8.0).contains(&time) || track.beat <= 0.0 {
            return Err(Error::DropTooCloseToEdge);
        }
        let beats = ((time - track.first_beat) / track.beat).round_ties_even();
        let drop = ((track.first_beat + beats * track.beat) * 1000.0).round() / 1000.0;
        track.drop_at = drop;
        track.drop_points.retain(|t| (t - drop).abs() > 1.0);
        track.drop_points.push(drop);
        track.drop_points.sort_by(f64::total_cmp);
        store::write_json(&self.user.join(layout::MUSIC).join(format!("{code}.json")), &track)?;
        Ok(track)
    }

    /// The song unused for the longest time, so videos do not repeat music.
    pub fn next_track(&self) -> Result<Option<Track>> {
        let mut tracks = self.tracks()?;
        tracks.sort_by(|a, b| a.last_used.unwrap_or(0.0).total_cmp(&b.last_used.unwrap_or(0.0)));
        Ok(tracks.into_iter().next())
    }
}
