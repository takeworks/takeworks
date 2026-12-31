//! Captions for a timeline: what is said in the user's files is heard on this computer, without an agent. What an
//! agent wrote for its scenes is known already.

use std::{collections::HashMap, fs, path::Path, sync::PoisonError, time::Duration};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use takeworks_cut::{Loudness, fit_words};
use takeworks_page::captions::times;
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_sound::Wav;
use takeworks_speech::{Phrase, Recognizer};
use takeworks_timeline::{
    CaptionLook, Color, Copy, FPS, Item, Kind, Media, Placed, Text, Timeline, Track, Word, apply_word_fixes,
    captions_of,
};
use takeworks_video::{Sentence, Video};

use super::{
    Maker,
    caption_place::{Obstacles, Room, Seen},
    timeline::{SHIPPED, SONG},
    write_json,
};
use crate::{Error, Result, production::Captioning, work::busy};

/// Silence put before a sound, because the recognizer cuts off words at the very start. In seconds.
const LEAD: f64 = 0.3;
/// Nobody takes this long for a word, in pictures. What seems to is a noise.
const DRAWN_OUT: u32 = 75;
/// Or this long for each of several words.
const SLOW: u32 = 36;
/// A silence that ends a word, in steps of 10 ms.
const HUSH: usize = 25;
/// A file up to this long is heard as a whole, in pictures. Of a longer one what is used, and a bit around it.
const WHOLE: u32 = 300 * FPS;
const AROUND: u32 = 30 * FPS;
/// Less than this is no voice. The recognizer sometimes hears words in silence.
const SILENT: f64 = 0.002;
/// A pause that ends a stretch of speech, in pictures.
const PAUSE: u32 = 18;
/// What the captions of each scene were made from, in `build`.
const SCENES: &str = "captioned.json";

/// How captions look when they are made, and how many words are seen at once.
#[derive(Debug, Clone)]
struct Dress {
    text: Text,
    pace: (u8, Option<Color>),
    x: f64,
    /// `None`: a free place is looked for.
    y: Option<f64>,
}

/// The words of a file, for as much of it as was heard. In pictures of the file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Heard {
    pub(super) from: u32,
    pub(super) to: u32,
    pub(super) words: Vec<(String, u32, u32)>,
}

/// A file somebody speaks in, and the part of it that is on the timeline.
#[derive(Debug, Clone)]
pub(super) struct Speaker {
    pub(super) media: Media,
    pub(super) from: u32,
    pub(super) to: u32,
}

/// New captions for some files.
pub(super) struct Captions {
    lines: Vec<(String, Vec<Item>)>,
}

/// Whether somebody may speak in this file. Songs and sounds of the app are not asked.
pub(super) fn may_speak(media: &Media) -> bool {
    let is_own = !media.footage.starts_with(SHIPPED) && !media.footage.starts_with(SONG);
    media.sound && is_own && !media.is_page_music() && matches!(media.kind, Kind::Video | Kind::Audio | Kind::Scene)
}

/// Where what was heard in a file is kept, in `build`.
pub(super) fn note_of(media: &Media) -> String {
    format!("heard-{}.json", media.clip)
}

fn has_captions(timeline: &Timeline, media: &str) -> bool {
    timeline.items.iter().any(|item| item.track == Track::Captions && item.media == media)
}

/// The files that are heard, each once. Scenes that show captions of their own need no others.
fn speakers(timeline: &Timeline, page_has_captions: bool) -> Vec<Speaker> {
    let mut all: Vec<Speaker> = Vec::new();
    for part in timeline.placed().iter().filter(|part| part.is_heard() && may_speak(part.media)) {
        if part.media.is_scene() && page_has_captions {
            continue;
        }
        let (from, to) = (part.picture(0), part.picture(part.moving()));
        match all.iter_mut().find(|speaker| speaker.media.id == part.media.id) {
            Some(speaker) => (speaker.from, speaker.to) = (speaker.from.min(from), speaker.to.max(to)),
            None => all.push(Speaker { media: part.media.clone(), from, to }),
        }
    }
    all
}

impl Maker {
    /// How captions stand, for the interface.
    pub(super) fn captions_view(&self, timeline: &Timeline) -> Value {
        let state = self.production.captioning.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let speakers = speakers(timeline, self.page_has_captions());
        let is_missing = |speaker: &&Speaker| {
            // where nobody was heard there is nothing to write
            !has_captions(timeline, &speaker.media.id) && self.heard_in(speaker).is_none_or(|h| !h.words.is_empty())
        };
        let missing = speakers.iter().filter(is_missing).count();
        // the words of scenes are known, so nothing has to be heard for them
        let listens = speakers.iter().any(|speaker| !speaker.media.is_scene());
        json!({"state": state, "files": speakers.len(), "missing": missing, "listens": listens,
            "can_listen": self.desk.recognizer.is_ready()})
    }

    /// What was heard in this part of a file, when somebody listened to it already.
    pub(super) fn heard_in(&self, Speaker { media, from, to }: &Speaker) -> Option<Heard> {
        let note = fs::read(self.production.folder().join("build").join(note_of(media))).ok()?;
        let heard: Heard = serde_json::from_slice(&note).ok()?;
        (heard.from <= *from && *to <= heard.to).then_some(heard)
    }

    fn page_times(&self) -> Vec<(f64, f64)> {
        if self.production.read(|video| video.by_hand) {
            return Vec::new();
        }
        fs::read_to_string(self.production.web().join("index.html")).map(|page| times(&page)).unwrap_or_default()
    }

    fn page_has_captions(&self) -> bool {
        !self.page_times().is_empty()
    }

    /// Starts to make captions, while the user goes on. `again`: also for files that have some.
    pub(super) fn start_captions(&self, look: Option<CaptionLook>, again: bool) -> Result<()> {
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
            let made = tokio::select! {
                () = maker.production.stop_captions.notified() => Ok(()),
                made = maker.make_captions(look, again) => match made {
                    // the timeline may be another one now, and a change that waits for a yes comes first
                    Ok(_) if maker.production.read(|video| video.review.is_some()) => {
                        Err(Error::Refused("Keep or discard the edit first"))
                    }
                    Ok(captions) => maker.change_items(|timeline| {
                        captions.put_on(timeline);
                        Ok(())
                    }),
                    Err(e) => Err(e),
                },
            };
            let problem = made.err().map(|e| {
                takeworks_video::diagnostic!("no captions: {e:?}");
                if e.is_for_user() { e.to_string() } else { "The captions could not be made. Try again".into() }
            });
            *maker.production.captioning.lock().unwrap_or_else(PoisonError::into_inner) =
                Captioning { problem: problem.unwrap_or_default(), ..Captioning::default() };
            maker.production.change(|_| ());
            maker.draw_cover();
        });
        Ok(())
    }

    pub(super) fn tell_captioning(&self, step: &str, file: &str) {
        let mut state = self.production.captioning.lock().unwrap_or_else(PoisonError::into_inner);
        if state.is_running {
            (state.step, state.file) = (step.to_owned(), file.to_owned());
            drop(state);
            self.production.change(|_| ());
        }
    }

    /// Hears what is said and finds a place for it. Nothing changes yet.
    pub(super) async fn make_captions(&self, look: Option<CaptionLook>, again: bool) -> Result<Captions> {
        let page_times = self.page_times();
        let timeline = self.current_timeline().ok_or(Error::Refused("This video has no timeline to edit yet"))?;
        let mut speakers = speakers(&timeline, !page_times.is_empty());
        if speakers.is_empty() {
            return Err(Error::Refused(if page_times.is_empty() {
                "Nobody speaks on this timeline. Add a clip or a voice first"
            } else {
                "The scenes have captions of their own. Add a clip with speech to caption it"
            }));
        }
        speakers.retain(|speaker| again || !has_captions(&timeline, &speaker.media.id));
        if speakers.is_empty() {
            return Err(Error::Refused("Every clip has its captions already"));
        }
        if speakers.iter().any(|speaker| speaker.media.copy == Copy::Running) {
            return Err(Error::Refused("Your files are still being prepared. Make the captions in a moment"));
        }
        speakers.retain(|speaker| speaker.media.copy == Copy::Ready);
        let is_known = |speaker: &Speaker| speaker.media.is_scene();
        if !speakers.iter().all(is_known) && !self.desk.recognizer.is_ready() {
            return Err(Error::Refused("Captions need the model that hears speech. Install it first"));
        }

        let video = self.video();
        let frame = video.frame();
        let room = Room::of(frame, video.has_safe_zone());
        let dress = dress(&timeline, look, &room);
        let mut lines = Vec::new();
        for speaker in &speakers {
            let words = if speaker.media.is_scene() {
                scene_words(&video.sentences, &speaker.media)
            } else {
                self.tell_captioning("Listening", &speaker.media.name);
                apply_word_fixes(&timeline, &speaker.media.id, self.hear_file(speaker).await?)
            };
            let items = captions_of(&words, room.letters(&CaptionLook::Clean.text("")));
            let items = items.into_iter().map(|(words, until)| dressed(words, until, &dress));
            lines.push((speaker.media.id.clone(), items.collect::<Vec<Item>>()));
        }
        if lines.iter().all(|(_, items)| items.is_empty()) {
            return Err(Error::Refused("No speech was found on this timeline"));
        }
        self.refuse_unknown_letters(&lines)?;
        let mut captions = Captions { lines };
        if dress.y.is_none() {
            let mut with = timeline.clone();
            captions.put_on(&mut with);
            let made: Vec<String> = captions.lines.iter().map(|(media, _)| media.clone()).collect();
            let seen = self.look_for_faces(&with, &made).await?;
            captions.place(&with, &Obstacles { seen, frame, room: &room, page: page_times });
        }
        self.remember_scenes(&video, &speakers)?;
        Ok(captions)
    }

    pub(super) fn current_timeline(&self) -> Option<Timeline> {
        self.drawn_timeline().or_else(|| self.production.read(|video| video.timeline.known().cloned()))
    }

    /// Words in a writing the fonts do not have would be captions with nothing in them.
    fn refuse_unknown_letters(&self, lines: &[(String, Vec<Item>)]) -> Result<()> {
        let said: String = lines
            .iter()
            .flat_map(|(_, items)| items)
            .filter_map(|item| Some(item.text.as_ref()?.words.as_str()))
            .collect();
        let letters: Vec<char> = said.chars().filter(|c| c.is_alphabetic()).collect();
        let missing = self.letters_missing(&said)?;
        let lost = letters.iter().filter(|c| missing.contains(**c)).count();
        if lost * 2 > letters.len() {
            return Err(Error::Refused("The app has no font yet for the writing of this language"));
        }
        Ok(())
    }

    /// The words in a file of the user. They are kept, so that the next time takes no time.
    pub(super) async fn hear_file(&self, speaker: &Speaker) -> Result<Vec<Word>> {
        if let Some(heard) = self.heard_in(speaker) {
            return Ok(words_of(heard));
        }
        let (recognizer, build) = (self.desk.recognizer.clone(), self.production.folder().join("build"));
        let Speaker { media, from, to } = speaker.clone();
        busy(move |stop| {
            let (from, to) = if media.frames <= WHOLE {
                (0, media.frames)
            } else {
                (from.saturating_sub(AROUND), (to + AROUND).min(media.frames))
            };
            let sound = build.join(format!("clip-{}.wav", media.clip));
            let words = hear(&recognizer, &sound, (from, to), stop)?;
            let heard = Heard { from, to, words };
            write_json(&build.join(note_of(&media)), &heard)?;
            Ok(words_of(heard))
        })
        .await
    }

    /// The faces behind the captions of these files.
    async fn look_for_faces(&self, timeline: &Timeline, made: &[String]) -> Result<HashMap<String, Vec<Seen>>> {
        let folder = self.production.folder();
        let captions = timeline.captions();
        let new: Vec<_> = captions.iter().filter(|line| made.contains(&line.item.media)).collect();
        let mut wanted: HashMap<String, (Media, u32, u32)> = HashMap::new();
        let placed = timeline.placed();
        let is_filmed = |part: &&Placed| {
            part.item.track == Track::Main
                && matches!(part.media.kind, Kind::Video | Kind::Image)
                && part.media.copy == Copy::Ready
        };
        for part in placed.iter().filter(is_filmed) {
            for line in new.iter().filter(|line| line.start < part.end() && part.start < line.end) {
                let from = part.picture(line.start.max(part.start) - part.start);
                let to = part.picture(line.end.min(part.end()) - part.start);
                let entry = wanted.entry(part.media.id.clone()).or_insert((part.media.clone(), from, to));
                (entry.1, entry.2) = (entry.1.min(from), entry.2.max(to));
            }
        }
        if wanted.is_empty() {
            return Ok(HashMap::new());
        }
        self.tell_captioning("Finding a place clear of faces", "");
        busy(move |stop| {
            let finder = match takeworks_faces::Finder::new() {
                Ok(finder) => finder,
                Err(e) => {
                    takeworks_video::diagnostic!("faces: {e}");
                    return Ok(HashMap::new());
                }
            };
            let mut all = HashMap::new();
            for (id, (media, from, to)) in wanted {
                let is_photo = media.kind == Kind::Image;
                let kind = if is_photo { "jpg" } else { "mp4" };
                let file = folder.join("web/clips").join(format!("{}.{kind}", media.clip));
                let second = |picture: u32| f64::from(picture) / f64::from(FPS);
                let span = if is_photo { (0.0, 1.0) } else { (second(from), second(to).max(second(from) + 1.0)) };
                let size = (media.width.max(1), media.height.max(1));
                match finder.look_between(&file, size, 1, span, stop) {
                    Ok(looks) => {
                        let seen = looks
                            .into_iter()
                            .map(|(second, faces)| Seen { second: if is_photo { None } else { Some(second) }, faces });
                        all.insert(id, seen.collect());
                    }
                    Err(takeworks_faces::Error::Program(ProgramError::Stopped)) => {
                        return Err(ProgramError::Stopped.into());
                    }
                    // without them the captions are where they usually are
                    Err(e) => takeworks_video::diagnostic!("faces: {e}"),
                }
            }
            Ok(all)
        })
        .await
    }

    // ---- scenes an agent drew

    /// Remembers what the captions of these scenes say, to see later whether that changed.
    fn remember_scenes(&self, video: &Video, speakers: &[Speaker]) -> Result<()> {
        let file = self.production.folder().join("build").join(SCENES);
        let mut kept: HashMap<String, Value> = read_scenes(&file);
        for Speaker { media, .. } in speakers.iter().filter(|speaker| speaker.media.is_scene()) {
            kept.insert(media.id.clone(), said_in(&video.sentences, media));
        }
        if kept.is_empty() { Ok(()) } else { write_json(&file, &kept) }
    }

    /// After the page was drawn again: scenes that say something else now get other captions.
    pub(super) fn follow_script(&self) -> Result<()> {
        let file = self.production.folder().join("build").join(SCENES);
        let mut kept = read_scenes(&file);
        if kept.is_empty() {
            return Ok(());
        }
        self.production.change(|video| {
            let room = Room::of(video.frame(), video.has_safe_zone());
            let sentences = video.sentences.clone();
            let Some(timeline) = video.timeline.known_mut() else { return };
            let captioned = |media: &&Media| media.is_scene() && has_captions(timeline, &media.id);
            let scenes: Vec<Media> = timeline.media.iter().filter(captioned).cloned().collect();
            for media in &scenes {
                let said = said_in(&sentences, media);
                if kept.get(&media.id) == Some(&said) {
                    continue;
                }
                let dress = dress(timeline, None, &room);
                let words = scene_words(&sentences, media);
                let items = captions_of(&words, room.letters(&CaptionLook::Clean.text("")));
                let items = items.into_iter().map(|(words, until)| dressed(words, until, &dress)).collect();
                let revision = timeline.revision;
                timeline.caption(&media.id, items);
                // it belongs to the change of the page
                timeline.revision = revision;
                kept.insert(media.id.clone(), said);
            }
        });
        write_json(&file, &kept)
    }

    /// The frame has another shape. Captions that were in their usual place go to the usual place there.
    pub(super) fn move_captions(&self, old: takeworks_video::Frame) {
        self.production.change(|video| {
            let is_safe = video.has_safe_zone();
            let (old, new) = (Room::of(old, is_safe), Room::of(video.frame(), is_safe));
            let Some(timeline) = video.timeline.known_mut() else { return };
            for item in timeline.items.iter_mut().filter(|item| item.track == Track::Captions) {
                let Some(text) = &mut item.text else { continue };
                let at_once = item.caption.as_ref().map_or(0, |caption| caption.at_once);
                let place = old.places(text, at_once).iter().position(|y| (y - item.y).abs() < 1e-6);
                if (text.width - old.width).abs() < 1e-6 {
                    text.width = new.width;
                }
                if let Some(place) = place {
                    let places = new.places(text, at_once);
                    item.y = places.get(place).or(places.first()).copied().unwrap_or(item.y);
                }
            }
        });
    }
}

impl Captions {
    pub(super) fn put_on(&self, timeline: &mut Timeline) {
        for (media, items) in &self.lines {
            timeline.caption(media, items.clone());
        }
    }

    /// Puts every caption in a place where it covers nothing that matters.
    fn place(&mut self, with: &Timeline, obstacles: &Obstacles) {
        let is_new = |media: &str| self.lines.iter().any(|(id, _)| id == media);
        let captions = with.captions();
        let seen: Vec<_> = captions.iter().filter(|line| is_new(&line.item.media)).collect();
        let places = obstacles.places(with, &seen);
        for (media, items) in &mut self.lines {
            for item in items {
                item.y = places.get(media).copied().unwrap_or(item.y);
            }
        }
    }
}

/// How new captions look: like those that are there, unless something else is asked for.
fn dress(timeline: &Timeline, look: Option<CaptionLook>, room: &Room) -> Dress {
    let first = timeline.captions().first().map(|line| line.item.clone());
    let like = first.as_ref().and_then(|item| Some((item, item.text.clone()?, item.caption.clone()?)));
    match (look, like) {
        (None, Some((item, text, caption))) => {
            Dress { text, pace: (caption.at_once, caption.light), x: item.x, y: Some(item.y) }
        }
        (look, _) => {
            let look = look.unwrap_or_default();
            Dress { text: Text { width: room.width, ..look.text("") }, pace: look.pace(), x: 0.5, y: None }
        }
    }
}

fn dressed(words: &[Word], until: u32, dress: &Dress) -> Item {
    let item = Item::of_words(words, until, &dress.text, dress.pace);
    Item { x: dress.x, y: dress.y.unwrap_or(item.y), ..item }
}

fn read_scenes(file: &Path) -> HashMap<String, Value> {
    fs::read(file).ok().and_then(|file| serde_json::from_slice(&file).ok()).unwrap_or_default()
}

fn is_spoken(word: &str) -> bool {
    word.contains(char::is_alphanumeric)
}

#[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a video is a few hours long at most")]
fn picture(second: f64) -> u32 {
    (second.max(0.0) * f64::from(FPS)).round() as u32
}

pub(super) fn words_of(heard: Heard) -> Vec<Word> {
    heard.words.into_iter().map(|(text, start, end)| Word { text, start, end }).collect()
}

/// The second at which each word is said. An older video does not know them, so there they share the time.
fn word_times(sentence: &Sentence) -> Vec<f64> {
    let words: Vec<&str> = sentence.text.split_whitespace().filter(|word| is_spoken(word)).collect();
    if sentence.words.len() == words.len() {
        return sentence.words.clone();
    }
    let sizes = words.iter().map(|word| u32::try_from(word.chars().count()).map_or(1.0, f64::from) + 1.0);
    let whole: f64 = sizes.clone().sum();
    let mut done = 0.0;
    let time = sizes.map(|size| {
        done += size;
        sentence.start + (sentence.end - sentence.start) * (done - size) / whole.max(1.0)
    });
    time.collect()
}

/// What is said in a scene and when, in pictures of the scene.
fn scene_words(sentences: &[Sentence], scene: &Media) -> Vec<Word> {
    let mut all: Vec<Word> = Vec::new();
    for sentence in sentences {
        let end = picture(sentence.end);
        let mut times = word_times(sentence).into_iter().peekable();
        for word in sentence.text.split_whitespace() {
            // a lone dash is not said, so it has no time of its own
            let Some(start) = is_spoken(word).then(|| times.next()).flatten() else {
                if let Some(last) = all.last_mut() {
                    last.text = format!("{} {word}", last.text);
                }
                continue;
            };
            let until = times.peek().map_or(end, |next| picture(*next));
            all.push(Word { text: word.to_owned(), start: picture(start), end: until });
        }
    }
    let (first, last) = (scene.first, scene.first + scene.frames);
    let here = all.into_iter().filter(|word| (first..last).contains(&word.start));
    here.map(|word| Word { start: word.start - first, end: word.end.min(last) - first, ..word }).collect()
}

fn said_in(sentences: &[Sentence], scene: &Media) -> Value {
    json!(scene_words(sentences, scene).iter().map(|word| (&word.text, word.start)).collect::<Vec<_>>())
}

/// Hears a stretch of a file. The words come with their pictures in the whole file.
fn hear(recognizer: &Recognizer, sound: &Path, (from, to): (u32, u32), stop: &Stop) -> Result<Vec<(String, u32, u32)>> {
    let not_heard = |e| match e {
        ProgramError::Failed { reason, .. } => Error::NotHeard(reason),
        ProgramError::NotStarted { reason, .. } => Error::NotHeard(reason.to_string()),
        other => other.into(),
    };
    let folder = tempfile::tempdir()?;
    let clear = folder.path().join("clear.wav");
    let second = |picture: u32| f64::from(picture) / f64::from(FPS);
    let (start, length) = (second(from), second(to.saturating_sub(from)));
    let mut convert = arguments!["-ss", start.to_string(), "-t", length.to_string(), "-i", sound];
    convert.extend(arguments!["-ar", "16000", "-ac", "1", "-af", "adelay=300:all=1,apad=pad_dur=0.5", &clear]);
    Run::ffmpeg(convert).patience(Duration::from_secs(300)).wait(stop).map_err(not_heard)?;
    let heard = Wav::read(&clear)?;
    let samples = heard.mono();
    if loudness(&samples, 0.0, f64::MAX) < SILENT / 4.0 {
        return Ok(Vec::new());
    }
    let words = recognizer.words(&clear, "auto", stop).map_err(not_heard)?;
    let words = in_time(whole_words(words), &heard).into_iter().map(|word| {
        let at = |second: f64| from + picture(second - LEAD);
        (word.text, at(word.start), at(word.end).max(at(word.start) + 1).min(to))
    });
    let words: Vec<_> = words.filter(|(_, start, _)| *start < to).collect();
    let loud = |a: u32, b: u32| {
        loudness(&samples, second(a.saturating_sub(from)) + LEAD, second(b.saturating_sub(from)) + LEAD)
    };
    Ok(spoken(words, loud))
}

/// Signs that were heard on their own go with the word before them.
fn whole_words(heard: Vec<Phrase>) -> Vec<Phrase> {
    let mut words: Vec<Phrase> = Vec::new();
    for phrase in heard {
        match words.last_mut() {
            Some(last) if !is_spoken(&phrase.text) => last.text += &phrase.text,
            None if !is_spoken(&phrase.text) => {}
            _ => words.push(phrase),
        }
    }
    words
}

/// Words after a pause are often heard too early. They go to where the voice begins, as in every other voice of the app.
fn in_time(mut words: Vec<Phrase>, sound: &Wav) -> Vec<Phrase> {
    // the loudness is measured for 48000 samples a second, and this sound has 16000
    let samples: Vec<i16> = sound.samples.iter().flat_map(|sample| [*sample; 3]).collect();
    let text: Vec<String> = words.iter().map(|word| word.text.split_whitespace().collect()).collect();
    let times = words.iter().map(|word| word.start).collect();
    let (start, end) = (words.first().map_or(0.0, |word| word.start), words.last().map_or(0.0, |word| word.end));
    let mut said = [Sentence { text: text.join(" "), start, end, words: times, ..Sentence::default() }];
    #[expect(clippy::cast_precision_loss, reason = "a count of samples")]
    let duration = samples.len() as f64 / 48_000.0;
    let voice = Loudness::of(&samples, 1);
    fit_words(&mut said, &voice, duration);
    let hushes: Vec<f64> = voice.pauses(HUSH).iter().map(|(from, _)| *from as f64 / 100.0).collect();
    for i in 0..words.len().min(said[0].words.len()) {
        words[i].start = said[0].words[i];
        // the one before ends no later than this one begins
        if i > 0 {
            words[i - 1].end = words[i - 1].end.min(words[i].start);
        }
    }
    for word in &mut words {
        // the last word before a pause is often heard until the end of it
        let hush = hushes.iter().copied().find(|hush| (word.start..word.end).contains(hush));
        word.end = hush.unwrap_or(word.end).max(word.start + 0.06);
    }
    words
}

/// Leaves out what was heard where there is only silence. `loud`: how loud it is between two pictures.
fn spoken(words: Vec<(String, u32, u32)>, loud: impl Fn(u32, u32) -> f64) -> Vec<(String, u32, u32)> {
    let mut phrases: Vec<Vec<(String, u32, u32)>> = Vec::new();
    for word in words {
        match phrases.last_mut() {
            Some(phrase) if phrase.last().is_some_and(|last| word.1 < last.2 + PAUSE) => phrase.push(word),
            _ => phrases.push(vec![word]),
        }
    }
    phrases.retain(|phrase| {
        let (start, end) = (phrase[0].1, phrase[phrase.len() - 1].2);
        let count = u32::try_from(phrase.len()).unwrap_or(u32::MAX);
        loud(start, end) >= SILENT && (end - start) / count < if count == 1 { DRAWN_OUT } else { SLOW }
    });
    phrases.concat()
}

/// The average of 16000 samples a second between two seconds.
fn loudness(samples: &[f64], from: f64, to: f64) -> f64 {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a place in a file")]
    let at = |second: f64| ((second * 16_000.0) as usize).min(samples.len());
    let part = &samples[at(from)..at(to).max(at(from))];
    #[expect(clippy::cast_precision_loss, reason = "a count of samples")]
    let count = part.len().max(1) as f64;
    (part.iter().map(|sample| sample * sample).sum::<f64>() / count).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(text: &str, start: f64, end: f64) -> Phrase {
        Phrase { start, end, text: text.into() }
    }

    #[test]
    fn signs_and_silence_are_no_words() {
        let heard =
            vec![phrase("-", 0.0, 0.1), phrase("Ice", 0.3, 0.6), phrase(",", 0.6, 0.7), phrase("floats", 0.7, 1.0)];
        let words: Vec<String> = whole_words(heard).into_iter().map(|word| word.text).collect();
        assert_eq!(words, ["Ice,", "floats"]);

        let said = |text: &str, start| (text.to_owned(), start, start + 9);
        let words = vec![said("Ice", 0), said("floats", 10), said("Thank", 90), said("you", 100)];
        let left = spoken(words, |from, _| if from < 50 { 0.1 } else { 0.0001 });
        assert_eq!(left, [said("Ice", 0), said("floats", 10)], "nobody said thank you");
        let noise = vec![("Thank".to_owned(), 0, 165), ("you.".to_owned(), 165, 269)];
        assert!(spoken(noise, |_, _| 0.1).is_empty(), "a harbour did not say it either");
        let noise = ["I'll", "see", "you", "next", "time."].into_iter().zip((0..).step_by(54));
        let noise = noise.map(|(text, start)| (text.to_owned(), start, start + 54)).collect();
        assert!(spoken(noise, |_, _| 0.1).is_empty(), "and not this slowly");
    }

    #[test]
    fn a_word_begins_with_the_voice_and_not_in_the_pause_before_it() {
        // a voice, silence from second 1 to 2, and the voice again
        let sample = |i: usize| if (16_000..32_000).contains(&i) { 0 } else { [9000, -9000][i / 20 % 2] };
        let sound = Wav { channels: 1, rate: 16_000, samples: (0..48_000).map(sample).collect() };
        let heard = [("Ice", 0.0, 0.5), ("floats.", 0.5, 1.5), ("When", 1.5, 2.3), ("cold.", 2.3, 2.9)];
        let words = in_time(heard.map(|(text, start, end)| phrase(text, start, end)).into(), &sound);
        assert!((words[2].start - 2.0).abs() < 0.08, "{words:?}");
        assert!(words[1].end <= 1.05 && words[3].start > words[2].start, "{words:?}");
    }

    #[test]
    fn a_scene_has_the_words_that_begin_in_it() {
        let sentence = Sentence {
            text: "Ice floats — on water".into(),
            start: 0.5,
            end: 2.5,
            words: vec![0.5, 1.0, 1.5, 2.0],
            ..Sentence::default()
        };
        let scene = |first, frames| Media { kind: Kind::Scene, first, frames, ..Media::default() };
        let said = |scene: &Media| -> Vec<(String, u32, u32)> {
            let words = scene_words(std::slice::from_ref(&sentence), scene);
            words.into_iter().map(|word| (word.text, word.start, word.end)).collect()
        };
        assert_eq!(said(&scene(0, 45)), [("Ice".into(), 15, 30), ("floats —".into(), 30, 45)]);
        assert_eq!(said(&scene(45, 40)), [("on".into(), 0, 15), ("water".into(), 15, 30)]);
    }
}
