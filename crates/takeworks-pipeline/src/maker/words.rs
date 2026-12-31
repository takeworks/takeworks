//! Word-based editing for a video's timeline: listening to footage on this computer, building the transcript view,
//! and resolving silence/filler cuts for Studio and the agent.

use std::{collections::HashMap, fs, sync::PoisonError};

use serde_json::{Value, json};
use takeworks_timeline::{Copy, Media, Timeline, Track, Word, transcript_of};

use super::{
    Maker,
    captions::{Heard, Speaker, may_speak, note_of, words_of},
};
use crate::{Error, Result, production::Captioning};

/// Main-track talking footage clips (never drawn scenes), each once with its used file frame span.
fn talking_clips(timeline: &Timeline) -> Vec<Speaker> {
    let mut all: Vec<Speaker> = Vec::new();
    for part in timeline.placed().iter().filter(|part| {
        part.item.track == Track::Main && !part.media.is_scene() && part.is_heard() && may_speak(part.media)
    }) {
        let (from, to) = (part.picture(0), part.picture(part.moving()));
        match all.iter_mut().find(|speaker| speaker.media.id == part.media.id) {
            Some(speaker) => (speaker.from, speaker.to) = (speaker.from.min(from), speaker.to.max(to)),
            None => all.push(Speaker { media: part.media.clone(), from, to }),
        }
    }
    all
}

/// Reconstructs word spans from caption items when no `heard-*.json` file is on disk yet.
fn words_from_captions(timeline: &Timeline, media_id: &str) -> Vec<Word> {
    let mut items: Vec<_> =
        timeline.items.iter().filter(|item| item.track == Track::Captions && item.media == media_id).collect();
    items.sort_by_key(|item| item.from);
    let mut words = Vec::new();
    for item in items {
        let (Some(text), Some(caption)) = (&item.text, &item.caption) else { continue };
        let tokens: Vec<&str> = text.words.split_whitespace().collect();
        for (i, token) in tokens.iter().enumerate() {
            let Some(&offset) = caption.words.get(i) else { break };
            let start = item.from + offset;
            let end = caption.words.get(i + 1).map_or(item.from + item.length, |next| item.from + next).max(start + 1);
            words.push(Word { text: (*token).to_owned(), start, end });
        }
    }
    words
}

impl Maker {
    /// Any words already heard for a media file (even if only a stretch was heard).
    fn any_heard(&self, media: &Media) -> Option<Heard> {
        let note = fs::read(self.production.folder().join("build").join(note_of(media))).ok()?;
        serde_json::from_slice(&note).ok()
    }

    /// All heard words available on disk (or via captions) for non-scene main-track clips.
    pub(super) fn heard_map(&self, timeline: &Timeline) -> HashMap<String, Vec<Word>> {
        let mut map = HashMap::new();
        for media in timeline.media.iter().filter(|media| !media.is_scene()) {
            let words = self.any_heard(media).map(words_of).unwrap_or_else(|| words_from_captions(timeline, &media.id));
            if !words.is_empty() {
                map.insert(media.id.clone(), words);
            }
        }
        map
    }

    /// The transcript and status for the Studio Words panel.
    pub(super) fn words_view(&self, timeline: &Timeline) -> Value {
        let is_drawn = !self.production.read(|video| video.by_hand);
        if is_drawn {
            return json!({
                "drawn": true,
                "files": 0,
                "missing": 0,
                "can_listen": false,
                "words": [],
                "silences": [],
                "cut_out": [],
            });
        }
        let speakers = talking_clips(timeline);
        let missing = speakers.iter().filter(|speaker| self.heard_in(speaker).is_none()).count();
        let heard = self.heard_map(timeline);
        let transcript = transcript_of(timeline, &heard);
        json!({
            "drawn": false,
            "files": speakers.len(),
            "missing": missing,
            "can_listen": self.desk.recognizer.is_ready(),
            "words": transcript.words,
            "silences": transcript.silences,
            "cut_out": transcript.cut_out,
        })
    }

    /// Compact word data written into `timeline.json` for agents.
    pub(super) fn words_for_agent(&self, timeline: &Timeline) -> Option<Value> {
        if !self.production.read(|video| video.by_hand) {
            return None;
        }
        let heard = self.heard_map(timeline);
        if heard.is_empty() {
            return None;
        }
        let transcript = transcript_of(timeline, &heard);
        let words: Vec<Value> = transcript.words.iter().map(|w| json!([w.text, w.start, w.end])).collect();
        let fillers: Vec<Value> = transcript
            .words
            .iter()
            .filter(|w| w.filler)
            .map(|w| json!({"word": w.text, "start": w.start, "end": w.end}))
            .collect();
        Some(json!({
            "words": words,
            "long_silences": transcript.silences,
            "filler_words": fillers,
        }))
    }

    /// Listens to any un-heard talking clips on the main track in the background, without creating captions.
    pub(super) fn start_hearing(&self) -> Result<()> {
        if !self.production.read(|video| video.by_hand) {
            return Err(Error::Refused("The voice in a drawn video is not footage, so words cannot be cut here"));
        }
        {
            let mut state = self.production.captioning.lock().unwrap_or_else(PoisonError::into_inner);
            if state.is_running {
                return Ok(());
            }
            *state = Captioning { is_running: true, ..Captioning::default() };
        }
        self.production.change(|_| ());
        let maker = self.clone();
        tokio::spawn(async move {
            let heard = tokio::select! {
                () = maker.production.stop_captions.notified() => Ok(()),
                result = maker.hear_all_talking() => result.map(drop),
            };
            let problem = heard.err().map(|e| {
                takeworks_video::diagnostic!("no words: {e:?}");
                if e.is_for_user() { e.to_string() } else { "The words could not be heard. Try again".into() }
            });
            *maker.production.captioning.lock().unwrap_or_else(PoisonError::into_inner) =
                Captioning { problem: problem.unwrap_or_default(), ..Captioning::default() };
            maker.production.change(|_| ());
        });
        Ok(())
    }

    /// Listens to every talking main-track clip that has not been heard yet and returns the heard word map.
    pub(super) async fn hear_all_talking(&self) -> Result<HashMap<String, Vec<Word>>> {
        if !self.production.read(|video| video.by_hand) {
            return Err(Error::Refused("The voice in a drawn video is not footage, so words cannot be cut here"));
        }
        let timeline = self.current_timeline().ok_or(Error::Refused("This video has no timeline to edit yet"))?;
        let mut speakers = talking_clips(&timeline);
        if speakers.is_empty() {
            return Err(Error::Refused("Nobody speaks on this timeline. Add a clip with speech first"));
        }
        if speakers.iter().any(|speaker| speaker.media.copy == Copy::Running) {
            return Err(Error::Refused("Your files are still being prepared. Try again in a moment"));
        }
        speakers.retain(|speaker| speaker.media.copy == Copy::Ready);
        let need_listen = speakers.iter().any(|speaker| self.heard_in(speaker).is_none());
        if need_listen && !self.desk.recognizer.is_ready() {
            return Err(Error::Refused("Hearing speech needs the local speech model. Install it first"));
        }
        for speaker in &speakers {
            if self.heard_in(speaker).is_none() {
                self.tell_captioning("Listening", &speaker.media.name);
                self.hear_file(speaker).await?;
            }
        }
        let map = self.heard_map(&timeline);
        if map.is_empty() {
            return Err(Error::Refused("No speech was found on this timeline"));
        }
        Ok(map)
    }
}
