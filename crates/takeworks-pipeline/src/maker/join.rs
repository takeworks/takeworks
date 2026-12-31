//! Cuts the chosen sentences out of the footage: first the sound, then the picture that goes with it.

use std::{fs, path::Path, time::Duration};

use serde_json::{Map, Value, json};
use takeworks_cut::{Footage, Kept, Loudness, Piece, Word, cut, fit_words};
use takeworks_media::{Join, Reframe, Size, reframe};
use takeworks_programs::{Run, arguments};
use takeworks_sound::Wav;
use takeworks_video::{CutNarration, Sentence};

use super::{Maker, choose::read_sound, find_part::part_folder, voice::read_json, write_json};
use crate::{Error, Result, text::counted, work::busy};

/// The sentences of a cut, in order.
fn kept(narration: &CutNarration) -> Vec<Kept> {
    let sentences = narration.scenes.iter().flat_map(|scene| &scene.sentence);
    sentences.filter_map(|sentence| serde_json::from_value(sentence.clone()).ok()).collect()
}

fn no_picture(e: takeworks_media::Error) -> Error {
    match e {
        takeworks_media::Error::Program(takeworks_programs::Error::Failed { reason, .. }) => Error::NoJoin(reason),
        other => other.into(),
    }
}

/// Writes `video.json` and `build/data.json` so `takeworks_sound::mix` lays music softly under cut speech.
fn write_cut_mix_inputs(
    folder: &Path,
    title: &str,
    duration: f64,
    sentences: &[Sentence],
    mut settings: Map<String, Value>,
) -> Result<()> {
    settings.extend([
        ("pack".to_owned(), json!("story")),
        ("title".to_owned(), json!(title)),
        ("scenes".to_owned(), json!([])),
    ]);
    write_json(&folder.join("video.json"), &settings)?;
    let timeline: Vec<Value> =
        sentences.iter().map(|sentence| json!({"start": sentence.start, "soft": true, "mood": "calm"})).collect();
    write_json(&folder.join("build/data.json"), &json!({"duration": duration, "timeline": timeline}))
}

impl Maker {
    /// Joins the sentences without stumbles, and says when every word is heard.
    pub(super) async fn cut_footage(&self) -> Result<()> {
        self.production.step("Cutting stumbles and joining lines");
        let (parts, folder) = (self.parts(), self.production.folder());
        let build = folder.join("build");
        let (narration, title, wants_music) = self.production.read(|video| {
            let has_song = video.music.as_ref().and_then(|music| music.code.as_deref()).is_some();
            (video.narration.clone().unwrap_or_default(), video.name.clone(), video.cut_music || has_song)
        });
        let joined = busy(move |stop| {
            let words: Vec<Word> = read_json(&build.join("words.json"))?;
            let sounds: Vec<Vec<i16>> = (0..parts.len()).map(|n| read_sound(&build, n)).collect::<Result<_>>()?;
            let board = narration.stuck.iter().filter_map(|line| Some(line["o"].as_u64()? as usize));
            let board: Vec<usize> = board.collect();
            let footage = Footage { parts: &parts, sounds: &sounds, words: &words };
            let nothing = Error::Refused("That would cut everything. Tell the agent which part to keep");
            let mut cut = cut(footage, &kept(&narration), &board).ok_or(nothing)?;

            let (raw, voice, mix) = (build.join("raw.wav"), build.join("voice.wav"), build.join("mix.wav"));
            Wav::write(&raw, 2, &cut.samples)?;
            let length = cut.duration.to_string();
            let words =
                arguments!["-i", &raw, "-af", "loudnorm=I=-15:TP=-1.5:LRA=11", "-ar", "48000", "-t", length, &voice];
            let louder = Run::ffmpeg(words).patience(Duration::from_secs(900)).wait(stop);
            let _ = fs::remove_file(&raw);
            louder.map_err(|e| match e {
                takeworks_programs::Error::Failed { reason, .. } => Error::NoJoinedSound(reason),
                other => other.into(),
            })?;
            if !wants_music {
                fs::copy(&voice, &mix)?;
            }
            write_json(&build.join("pieces.json"), &cut.pieces)?;
            fit_words(&mut cut.sentences, &Loudness::of(&Wav::read(&voice)?.samples, 2), cut.duration);
            Ok(cut)
        })
        .await?;
        if wants_music {
            self.production.step("Mixing music under the voice");
            let settings = self.music_settings().await?;
            write_cut_mix_inputs(&folder, &title, joined.duration, &joined.sentences, settings)?;
            self.mix().await?;
        }
        self.production.change(|video| {
            (video.duration, video.sentences, video.recheck) = (joined.duration, joined.sentences, Vec::new());
            video.other.insert("end_mark".into(), json!(joined.board));
        });
        self.join_picture(joined.pieces).await?;
        self.prepare_page().await
    }

    /// The pieces of the cut there is.
    pub(super) fn pieces(&self) -> Result<Vec<Piece>> {
        read_json(&self.production.folder().join("build/pieces.json"))
    }

    /// Joins the picture of the pieces and fits it into the frame of the video.
    pub(super) async fn join_picture(&self, pieces: Vec<Piece>) -> Result<()> {
        self.production.step(&format!("Joining {}", counted(pieces.len(), "clip")));
        let (build, web) = (self.production.folder().join("build"), self.production.web());
        fs::create_dir_all(&web)?;
        let parts = self.parts().into_iter().enumerate();
        let parts = parts.map(|(number, part)| (part, part_folder(&build, number).join("source.mp4"))).collect();
        let (duration, frame) = self.production.read(|video| (video.duration, video.frame()));
        let (camera, production) = (self.desk.camera.clone(), self.production.clone());
        let segments = busy(move |stop| {
            let wide = Join { parts, pieces: &pieces, duration, work: build }.write(stop).map_err(no_picture)?;
            let job = Reframe {
                wide,
                duration,
                joins: pieces.iter().map(|piece| piece.at as u32).collect(),
                target: web.join("footage.mp4"),
                frame: Size { width: frame.width, height: frame.height },
                // without it the app looks for faces itself
                finder: camera.face_finder(stop).unwrap_or_default(),
            };
            Ok(reframe(&job, stop, &|line| production.step(line))?)
        })
        .await?;
        if !segments.is_empty() {
            let segment = |(from, to, people): (u32, u32, usize)| (from.into(), to.into(), people as i64);
            self.production.change(|video| video.segments = segments.into_iter().map(segment).collect());
        }
        Ok(())
    }

    /// Footage that is missing, as in a video whose frame changed, is joined again.
    pub(super) async fn ensure_picture(&self) -> Result<()> {
        if self.production.web().join("footage.mp4").exists() {
            return Ok(());
        }
        if self.production.read(|video| video.is_beat) {
            return self.cut_to_beat().await;
        }
        self.join_picture(self.pieces()?).await
    }
}

#[cfg(test)]
mod tests {
    use takeworks_programs::Stop;
    use takeworks_sound::{Mix, mix};

    use super::*;

    #[test]
    fn speech_cut_with_epic_music_mixes_music_bed_under_voice() {
        let dir = tempfile::tempdir().unwrap();
        let build = dir.path().join("build");
        fs::create_dir_all(&build).unwrap();
        let sounds = dir.path().join("sounds");
        fs::create_dir_all(&sounds).unwrap();
        fs::write(sounds.join("catalogue.json"), "[]").unwrap();

        // Two seconds of stereo voice tone at 48 kHz.
        let count = 48_000 * 2;
        let samples: Vec<i16> = (0..count)
            .flat_map(|i| {
                let s = ((i as f64 * 220.0 * std::f64::consts::TAU / 48_000.0).sin() * 6000.0) as i16;
                [s, s]
            })
            .collect();
        Wav::write(&build.join("voice.wav"), 2, &samples).unwrap();

        let sentences = vec![Sentence { text: "Liftoff.".into(), start: 0.2, end: 1.6, ..Sentence::default() }];
        let mut settings = Map::new();
        settings.insert("score".into(), json!({"seed": 42, "mood": "epic"}));
        write_cut_mix_inputs(dir.path(), "Apollo", 2.0, &sentences, settings).unwrap();

        mix(&Mix { video: dir.path().to_path_buf(), sounds }, &Stop::default()).unwrap();
        let bed = Wav::read(&build.join("bed.wav")).unwrap();
        let mixed = Wav::read(&build.join("mix.wav")).unwrap();
        let bed_energy: f64 = bed.samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
        assert!(bed_energy > 1e6, "epic music bed must be audible, got energy {bed_energy}");
        assert!(!mixed.samples.is_empty());
    }
}
