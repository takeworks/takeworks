//! The timeline for agents: a file to read, and one tool to change it with the commands Studio uses.

use std::{collections::HashMap, fmt::Write, fs, sync::PoisonError};

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_sound::Catalogue;
use takeworks_timeline::{
    BleepStyle, CaptionLook, Command, Copy, CutSpan, FPS, Kind, Media, Refused, Timeline, Track, Word,
    match_bleep_words, transcript_of,
};

use super::{
    Maker,
    captions::Captions,
    place,
    timeline::{SHIPPED, SONG, try_again},
    write_json,
};
use crate::{Error, Result, work::busy};

/// The tool, after `./tw run`.
pub(super) const TOOL: &str = "edit_timeline";
/// What the agent reads.
const FILE: &str = "timeline.json";
/// The most changes at once.
const MOST: usize = 200;
/// The most files it is told about.
const MOST_FILES: usize = 200;

/// What the agent sends.
#[derive(Deserialize)]
struct Change {
    /// The revision it read.
    base: u64,
    commands: Vec<Value>,
}

/// A file it wants on the timeline, and which part of it.
#[derive(Deserialize)]
struct Use {
    footage: String,
    #[serde(default)]
    track: Option<Track>,
    #[serde(default)]
    index: Option<usize>,
    #[serde(default)]
    start: u32,
    #[serde(default)]
    row: Option<u32>,
    #[serde(default)]
    new_row: bool,
    #[serde(default)]
    from: Option<u32>,
    #[serde(default)]
    length: Option<u32>,
}

/// Captions it wants for what is said.
#[derive(Deserialize)]
struct Caption {
    #[serde(default)]
    look: Option<CaptionLook>,
    #[serde(default)]
    again: bool,
}

/// Word-based cuts it asks for: explicit picture ranges, long silences, and/or standalone filler words.
#[derive(Deserialize)]
struct WordCut {
    #[serde(default)]
    ranges: Vec<CutSpan>,
    #[serde(default)]
    silences: bool,
    #[serde(default)]
    fillers: bool,
}

/// A bleep it asks for: sensitive words or phrases heard on the timeline, explicit picture ranges, or both.
#[derive(Deserialize)]
struct BleepWish {
    #[serde(default)]
    ranges: Vec<CutSpan>,
    #[serde(default)]
    words: Vec<String>,
    #[serde(default)]
    style: BleepStyle,
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    clear: bool,
}

enum Step {
    Do(Box<Command>),
    Caption(Captions),
    WordCut(WordCut, HashMap<String, Vec<Word>>),
    Bleep(BleepWish, HashMap<String, Vec<Word>>),
    NoOp,
    Use(Use, Box<Media>),
}

impl Maker {
    /// Runs one of the app's tools for the agent, asked for as `[tool, input]`. The answer is for the agent.
    pub(super) async fn run_for_agent(&self, wish: &str) -> String {
        let Ok((tool, input)) = serde_json::from_str::<(String, Value)>(wish) else {
            return "The call could not be read. It has to be: <tool> <input JSON>".into();
        };
        if tool != TOOL {
            return format!("There is no tool named {tool}. The tool here is {TOOL}.");
        }
        match self.change_for_agent(&input, false).await {
            Ok(answer) => answer,
            Err(e) => format!("Nothing was changed. {}", e.told()),
        }
    }

    /// External MCP clients share Studio's validation and history, one undo per batch.
    pub async fn studio_edit(&self, input: &Value) -> Result<String> {
        let _turn = self.production.command.lock().await;
        if self.production.is_running() || self.production.read(|v| v.review.is_some() || v.request.is_some()) {
            return Err(Error::Refused("Finish the current work or review before editing the timeline"));
        }
        self.change_for_agent(input, true).await
    }

    async fn change_for_agent(&self, input: &Value, external: bool) -> Result<String> {
        let change = match Change::deserialize(input) {
            Ok(change) if !change.commands.is_empty() && change.commands.len() <= MOST => change,
            Ok(_) => return Ok(format!("Nothing was changed. Send 1 to {MOST} commands.")),
            Err(e) => {
                return Ok(format!(
                    "Nothing was changed. The input has to be {{\"base\": <revision you read>, \"commands\": [...]}}: {e}"
                ));
            }
        };
        if !self.can_cut() {
            return Ok("Nothing was changed. This video has no scenes that could be cut yet.".into());
        }
        self.begin_to_cut().await?;
        // listening takes a while, so the timeline is only changed after it
        let mut captions = Vec::new();
        for (i, command) in change.commands.iter().enumerate().filter(|(_, command)| command["do"] == "make_captions") {
            let made = match Caption::deserialize(command) {
                Ok(wish) => self.make_captions(wish.look, wish.again).await.map_err(|e| e.told()),
                Err(e) => Err(e.to_string()),
            };
            match made {
                Ok(made) => captions.push(made),
                Err(problem) => return Ok(format!("Nothing was changed. Command {}: {problem}", i + 1)),
            }
        }
        let mut heard: Option<HashMap<String, Vec<Word>>> = None;
        for (i, command) in change.commands.iter().enumerate() {
            let needs_words = command["do"] == "hear_words"
                || (command["do"] == "cut_words"
                    && (command["silences"].as_bool().unwrap_or(false)
                        || command["fillers"].as_bool().unwrap_or(false)))
                || (command["do"] == "bleep" && command["words"].as_array().is_some_and(|words| !words.is_empty()));
            if needs_words && heard.is_none() {
                match self.hear_all_talking().await {
                    Ok(map) => heard = Some(map),
                    Err(e) => return Ok(format!("Nothing was changed. Command {}: {}", i + 1, e.told())),
                }
            }
        }
        let mut captions = captions.into_iter();
        let maker = self.clone();
        let done = busy(move |_| {
            let mut steps = Vec::new();
            for (i, command) in change.commands.iter().enumerate() {
                let made = if command["do"] == "make_captions" { captions.next() } else { None };
                let step = if let Some(made) = made {
                    Ok(Step::Caption(made))
                } else if command["do"] == "hear_words" {
                    Ok(Step::NoOp)
                } else if command["do"] == "cut_words"
                    && (command["silences"].as_bool().unwrap_or(false)
                        || command["fillers"].as_bool().unwrap_or(false))
                {
                    WordCut::deserialize(command)
                        .map(|wish| Step::WordCut(wish, heard.clone().unwrap_or_default()))
                        .map_err(|e| e.to_string())
                } else if command["do"] == "bleep" && command.get("words").is_some() {
                    BleepWish::deserialize(command)
                        .map(|wish| Step::Bleep(wish, heard.clone().unwrap_or_default()))
                        .map_err(|e| e.to_string())
                } else {
                    maker.read_step(command)
                };
                match step {
                    Ok(step) => steps.push(step),
                    Err(problem) => return Ok(Err(format!("Nothing was changed. Command {}: {problem}", i + 1))),
                }
            }
            let mut place = 0;
            let edit = |timeline: &mut Timeline| apply(timeline, &steps, change.base, &mut place);
            match if external { maker.change_items(edit) } else { maker.change_as_agent(edit) } {
                Ok(()) => Ok(Ok(())),
                Err(Error::Timeline(Refused::Outdated)) => Ok(Err(format!(
                    "Nothing was changed: the timeline is another one since you read it. The person may have moved something, keep what they did. Read {FILE} again and send your commands for its new revision."
                ))),
                Err(e) => Ok(Err(format!("Nothing was changed. Command {}: {}", place + 1, e.told()))),
            }
        })
        .await?;
        if !external {
            self.tell_timeline().await?;
        }
        if let Err(problem) = done {
            return Ok(problem);
        }
        self.start_copies();
        self.reset_failed_clear_voice();
        self.start_clear_voice();
        self.draw_cover();
        Ok(self.production.read(|video| video.timeline.known().map(summary)).unwrap_or_default())
    }

    /// A command, with its file looked up. The problem is for the agent.
    fn read_step(&self, command: &Value) -> Result<Step, String> {
        if touches_lock(command) {
            return Err("Only the person can lock a row or unlock it".into());
        }
        if command["do"] != "use" {
            let frame = self.video().frame();
            return Command::deserialize(command)
                .map(|command| Step::Do(Box::new(command.in_frame(frame.width, frame.height))))
                .map_err(|e| e.to_string());
        }
        let wish = Use::deserialize(command).map_err(|e| e.to_string())?;
        let media = self.find(&wish.footage).and_then(|wanted| self.new_media(wanted)).map_err(|e| e.told())?;
        Ok(Step::Use(wish, Box::new(media)))
    }

    /// Writes what is on the timeline now, and what could be put there, next to the page.
    pub(super) async fn tell_timeline(&self) -> Result<()> {
        let Some(told) = self.studio_timeline().await? else { return Ok(()) };
        let web = self.production.web();
        busy(move |_| {
            fs::create_dir_all(&web)?;
            let draft = web.join(format!("{FILE}.part"));
            write_json(&draft, &told)?;
            Ok(fs::rename(draft, web.join(FILE))?)
        })
        .await
    }

    /// Current timeline with absolute frame positions and the assets available to Studio.
    pub async fn studio_timeline(&self) -> Result<Option<Value>> {
        let maker = self.clone();
        busy(move |_| {
            let video = maker.video();
            let drawn = maker.drawn_timeline();
            let Some(timeline) = drawn.as_ref().or(video.timeline.known()) else { return Ok(None) };
            let library = &maker.desk.library;
            let files = library.footage_for(place(&video))?;
            let files: Vec<Value> = files
                .iter()
                .take(MOST_FILES)
                .map(|file| json!({"footage": file.id, "name": file.name, "kind": file.kind, "seconds": file.seconds}))
                .collect();
            let songs = library.tracks()?;
            let songs: Vec<Value> = songs
                .iter()
                .take(MOST_FILES)
                .map(|song| json!({"footage": format!("{SONG}{}", song.code), "name": song.name, "seconds": song.duration}))
                .collect();
            let sounds = Catalogue::read(&maker.desk.places.kits.join("sounds"))?.view();
            let sounds: Vec<Value> = sounds
                .as_array()
                .into_iter()
                .flatten()
                .map(|sound| {
                    let name = sound["name"].as_str().unwrap_or_default();
                    json!({"footage": format!("{SHIPPED}{name}"), "about": sound["about"], "seconds": sound["duration"]})
                })
                .collect();
            let mut told = describe(timeline);
            told["frame"] = json!(video.frame().size());
            let levels = json!(timeline.page_levels());
            let heard = maker.page_sounds().iter().map(|part| ((*part).to_owned(), levels[*part].clone()));
            told["sound_of_the_scenes"] = Value::Object(heard.collect());
            told["can_be_added"] = json!({"footage": files, "songs": songs, "sounds": sounds});
            if let Some(words) = maker.words_for_agent(timeline) {
                told["words"] = words;
            }
            Ok(Some(told))
        })
        .await
    }

    /// A new message: the first change made for it is a new step to undo. Repairs after it belong to the same one.
    pub(super) fn begin_agent_step(&self) {
        *self.production.agent_step.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// Makes all the changes or none. `place`: the command it is at.
fn apply(timeline: &mut Timeline, steps: &[Step], base: u64, place: &mut usize) -> Result<()> {
    if base != timeline.revision {
        return Err(Refused::Outdated.into());
    }
    let (before, before_fixes) = (timeline.items.clone(), timeline.fixes.clone());
    for (i, step) in steps.iter().enumerate() {
        *place = i;
        match step {
            Step::Caption(captions) => captions.put_on(timeline),
            Step::NoOp => {}
            Step::WordCut(wish, heard) => {
                let mut ranges = wish.ranges.clone();
                if wish.silences || wish.fillers {
                    let transcript = transcript_of(timeline, heard);
                    if wish.silences {
                        ranges.extend(transcript.silences.iter().map(takeworks_timeline::Silence::cut));
                    }
                    if wish.fillers {
                        ranges.extend(
                            transcript
                                .words
                                .iter()
                                .filter(|word| word.filler)
                                .map(|word| CutSpan::new(word.start, word.end)),
                        );
                    }
                }
                if !ranges.is_empty() {
                    timeline.apply(&[Command::CutWords { ranges }], None)?;
                }
            }
            Step::Bleep(wish, heard) => {
                let mut ranges = wish.ranges.clone();
                if !wish.words.is_empty() {
                    let transcript = transcript_of(timeline, heard);
                    ranges.extend(match_bleep_words(&transcript, &wish.words));
                }
                if !ranges.is_empty() || wish.clear {
                    let bleep = Command::Bleep { ranges, style: wish.style, ids: wish.ids.clone(), clear: wish.clear };
                    timeline.apply(&[bleep], None)?;
                }
            }
            Step::Do(command) => timeline.apply(std::slice::from_ref(&**command), None)?,
            Step::Use(wish, media) => {
                let id = timeline.add_media((**media).clone());
                try_again(timeline, &id);
                let media = id.clone();
                let Use { track, index, start, row, new_row, .. } = *wish;
                timeline.apply(&[Command::Add { media: id, track, index, start, row, new_row }], None)?;
                let newest = |timeline: &Timeline| {
                    timeline
                        .items
                        .iter()
                        .filter(|item| item.media == media)
                        .max_by_key(|item| number(&item.id))
                        .cloned()
                };
                if let Some(item) = newest(timeline)
                    && (wish.from.is_some() || wish.length.is_some())
                {
                    let from = wish.from.unwrap_or_default();
                    let length = wish.length.unwrap_or(u32::MAX - from);
                    timeline.apply(&[Command::Trim { id: item.id.clone(), from, length, start: None }], None)?;
                    // a trimmed sound starts later, and this one was asked for at `start`
                    if item.track != Track::Main {
                        let start = Some(start);
                        timeline.apply(
                            &[Command::Move {
                                id: item.id,
                                index: None,
                                start,
                                track: None,
                                row: None,
                                new_row: false,
                            }],
                            None,
                        )?;
                    }
                }
            }
        }
    }
    timeline.revision = base + u64::from(timeline.items != before || timeline.fixes != before_fixes);
    Ok(())
}

/// The number in an id such as `i12`.
fn number(id: &str) -> u64 {
    id[1..].parse().unwrap_or_default()
}

/// The timeline as an agent reads it.
fn describe(timeline: &Timeline) -> Value {
    let seconds = |pictures: u32| (f64::from(pictures) / f64::from(FPS) * 100.0).round() / 100.0;
    let mut index = 0;
    let items = timeline.placed().into_iter().map(|part| {
        let mut told = serde_json::to_value(part.item).unwrap_or_default();
        told["start"] = json!(part.start);
        if !part.item.media.is_empty() {
            told["name"] = json!(part.media.name);
        }
        // where the keys are in the video, because that is how they are set
        let keys = part.item.keyed(part.media).into_iter().map(|(at, ease, properties)| {
            json!({"at": part.start + at, "ease": ease, "changes": properties, "pose": part.item.pose(part.media, at),
                "volume": part.item.loudness(part.media, at)})
        });
        if !part.item.keys.is_empty() {
            told["keys"] = keys.collect();
        }
        told["shown_from_second"] = json!(seconds(part.start));
        told["shown_to_second"] = json!(seconds(part.end()));
        if part.item.track == Track::Main {
            told["index"] = json!(index);
            index += 1;
        }
        told
    });
    let items: Vec<Value> = items.collect();
    let media = timeline.media.iter().map(|media| {
        let mut told = json!({
            "id": media.id, "name": media.name, "kind": media.kind, "footage": media.footage, "length": media.frames,
            "has_sound": media.sound, "copy": media.copy,
        });
        if !media.clicks.is_empty() {
            told["clicks"] = json!(media.clicks.iter().take(MOST_FILES).collect::<Vec<_>>());
        }
        if media.is_scene() {
            told["first_picture_on_page"] = json!(media.first);
            told["is_on_page"] = json!(media.copy == Copy::Ready);
        } else if media.kind != Kind::Audio && media.copy == Copy::Ready {
            told["picture"] = json!(format!("clips/{}.jpg", media.clip));
        }
        told
    });
    let captions = timeline.captions();
    let look = captions.first().map(|line| {
        let mut look = json!(line.item.text);
        look["words"].take();
        let caption = line.item.caption.clone().unwrap_or_default();
        json!({"text": look, "at_once": caption.at_once, "light": caption.light, "x": line.item.x, "y": line.item.y})
    });
    let captions = captions.iter().map(|line| {
        json!({"id": line.item.id, "start": line.start, "length": line.end - line.start,
            "shown_from_second": seconds(line.start), "shown_to_second": seconds(line.end), "words": line.text()})
    });
    json!({
        "captions": captions.collect::<Vec<_>>(), "look_of_captions": look,
        "revision": timeline.revision, "pictures_per_second": FPS, "length": timeline.frames(),
        "seconds": seconds(timeline.frames()), "items": items, "media": media.collect::<Vec<_>>(),
    })
}

/// What the agent needs to go on without reading the file again.
fn summary(timeline: &Timeline) -> String {
    let mut told = format!(
        "Done. The timeline is at revision {} and {:.2} seconds long. On it now (id, track and row, start, from, length, in pictures):\n",
        timeline.revision,
        timeline.seconds()
    );
    for part in timeline.placed() {
        let item = part.item;
        let track = match item.track {
            Track::Main => "main",
            Track::Music => "music",
            Track::Effects => "effects",
            Track::Layer => "layer",
            Track::Captions => "captions",
        };
        let name = match (&item.text, &item.shape) {
            (Some(text), _) => text.words.replace('\n', " / "),
            (None, Some(shape)) => format!("{:?}", shape.figure).to_lowercase(),
            (None, None) => part.media.name.replace('\n', " / "),
        };
        let track = if item.row > 0 { format!("{track}:{}", item.row) } else { track.to_owned() };
        let speed = if item.speed.is_usual() { String::new() } else { format!(" at speed {}", item.speed.times()) };
        let into = item.transition.map_or_else(String::new, |transition| {
            format!(" after a {} of {}", format!("{:?}", transition.way).to_lowercase(), transition.length)
        });
        let _ =
            writeln!(told, "{} {track} {} {} {} \"{name}\"{speed}{into}", item.id, part.start, item.from, item.length);
    }
    let captions = timeline.captions().len();
    if captions > 0 {
        let _ = writeln!(told, "{captions} captions, listed in {FILE}");
    }
    told
}

/// Whether an agent asks for something that only a person may do.
fn touches_lock(command: &Value) -> bool {
    command["do"] == "row" && command.get("locked").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_sees_rows_and_leaves_locks_alone() {
        let mut timeline = Timeline::default();
        let first = Step::Use(wish(json!({"footage": "a"})), media("a", Kind::Video, 90));
        let photo = Step::Use(wish(json!({"footage": "b", "track": "layer", "start": 10})), media("b", Kind::Image, 0));
        let circle = json!({"do": "add_shape", "figure": "circle", "start": 20, "row": 1, "new_row": true});
        let circle = Step::Do(Box::new(serde_json::from_value(circle).unwrap()));
        apply(&mut timeline, &[first, photo, circle], 0, &mut 0).unwrap();
        let told = describe(&timeline);
        assert_eq!((&told["items"][1]["row"], &told["items"][2]["shape"]["figure"]), (&json!(1), &json!("circle")));
        assert!(summary(&timeline).contains(" layer:2 20 0 90 \"circle\""));
        assert!(touches_lock(&json!({"do": "row", "track": "layer", "row": 1, "locked": false})));
        assert!(!touches_lock(&json!({"do": "row", "track": "layer", "row": 1, "hidden": true})));
    }

    fn media(clip: &str, kind: Kind, frames: u32) -> Box<Media> {
        Box::new(Media { clip: clip.into(), name: clip.into(), kind, frames, ..Media::default() })
    }

    fn wish(input: Value) -> Use {
        serde_json::from_value(input).unwrap()
    }

    #[test]
    fn many_changes_are_one_revision_or_none() {
        let mut timeline = Timeline::default();
        let steps = [
            Step::Use(wish(json!({"footage": "a", "from": 30, "length": 60})), media("a", Kind::Video, 300)),
            Step::Use(wish(json!({"footage": "b", "index": 0})), media("b", Kind::Image, 0)),
            Step::Use(
                wish(json!({"footage": "c", "track": "music", "start": 15, "from": 10})),
                media("c", Kind::Audio, 100),
            ),
        ];
        apply(&mut timeline, &steps, 0, &mut 0).unwrap();
        let found: Vec<_> =
            timeline.placed().iter().map(|p| (p.media.clip.clone(), p.start, p.item.from, p.item.length)).collect();
        let wanted = [("b", 0, 0, 90), ("a", 90, 30, 60), ("c", 15, 10, 90)];
        assert_eq!(found, wanted.map(|(clip, start, from, length)| (clip.to_owned(), start, from, length)));
        assert_eq!(timeline.revision, 1);

        let is_outdated = |result| matches!(result, Err(Error::Timeline(Refused::Outdated)));
        assert!(is_outdated(apply(&mut timeline, &steps, 0, &mut 0)));
        let mut place = 0;
        let wrong = Step::Do(Box::new(Command::Delete { ids: vec!["i99".into()] }));
        let first = Step::Do(Box::new(Command::Delete { ids: vec![timeline.items[0].id.clone()] }));
        assert!(apply(&mut timeline, &[first, wrong], 1, &mut place).is_err());
        assert_eq!(place, 1, "the agent is told which one was wrong");
    }

    #[test]
    fn an_agent_reads_places_in_the_video() {
        let mut timeline = Timeline::default();
        let steps = ["a", "b"].map(|name| Step::Use(wish(json!({"footage": name})), media(name, Kind::Video, 45)));
        apply(&mut timeline, &steps, 0, &mut 0).unwrap();
        let told = describe(&timeline);
        assert_eq!(
            (&told["seconds"], &told["items"][1]["start"], &told["items"][1]["index"]),
            (&json!(3.0), &json!(45), &json!(1))
        );
        assert_eq!(told["items"][1]["shown_from_second"], 1.5);
        assert!(summary(&timeline).contains(" main 45 0 45 \"b\""));

        let text = json!({"do": "add_text", "words": "Good\nmorning", "start": 5, "style": "note", "x": 0.3});
        let steps = [Step::Do(Box::new(serde_json::from_value(text).unwrap()))];
        apply(&mut timeline, &steps, 1, &mut 0).unwrap();
        let told = &describe(&timeline)["items"][2];
        assert_eq!(
            (&told["track"], &told["text"]["font"], &told["x"]),
            (&json!("layer"), &json!("patrick-hand"), &json!(0.3))
        );
        assert!(summary(&timeline).contains(" layer:1 5 0 90 \"Good / morning\""));

        // keys are told where they are in the video, the way they are set
        let id = timeline.items[1].id.clone();
        let moves = [
            json!({"do": "key", "id": id, "at": 50, "scale": 2.0, "volume": 0.5}),
            json!({"do": "animate", "ids": [id], "motion": "fade_out"}),
        ];
        let steps = moves.map(|command| Step::Do(Box::new(serde_json::from_value(command).unwrap())));
        apply(&mut timeline, &steps, 2, &mut 0).unwrap();
        let keys = &describe(&timeline)["items"][1]["keys"];
        assert_eq!((&keys[0]["at"], &keys[0]["changes"]), (&json!(50), &json!(["scale", "volume"])));
        assert_eq!((&keys[2]["at"], &keys[2]["pose"]["opacity"]), (&json!(89), &json!(0.0)));
    }

    #[test]
    fn an_agent_can_cut_words_silences_and_fillers() {
        let mut timeline = Timeline::default();
        let mut clip = media("talk", Kind::Video, 300);
        clip.sound = true;
        let steps = [Step::Use(wish(json!({"footage": "talk"})), clip)];
        apply(&mut timeline, &steps, 0, &mut 0).unwrap();
        let m_id = timeline.media[0].id.clone();
        let heard = HashMap::from([(
            m_id,
            vec![
                Word { text: "Um,".into(), start: 10, end: 18 },
                Word { text: "hello".into(), start: 20, end: 40 },
                Word { text: "world.".into(), start: 80, end: 100 },
                Word { text: "Bye.".into(), start: 110, end: 280 },
            ],
        )]);
        // Cut long silences and fillers in one atomic step.
        let cut = Step::WordCut(WordCut { ranges: vec![], silences: true, fillers: true }, heard.clone());
        apply(&mut timeline, &[cut], 1, &mut 0).unwrap();
        let after = transcript_of(&timeline, &heard);
        let texts: Vec<&str> = after.words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(texts, ["hello", "world.", "Bye."]);
        assert!(after.silences.is_empty());

        // Explicit range cut via Command::CutWords works identically.
        let cut_hello =
            json!({"do": "cut_words", "ranges": [{"start": after.words[0].start, "end": after.words[0].end}]});
        let step = Step::Do(Box::new(serde_json::from_value(cut_hello).unwrap()));
        apply(&mut timeline, &[step], 2, &mut 0).unwrap();
        let final_texts: Vec<String> = transcript_of(&timeline, &heard).words.into_iter().map(|w| w.text).collect();
        assert_eq!(final_texts, ["world.", "Bye."]);
    }

    #[test]
    fn an_agent_can_bleep_spoken_words_and_explicit_ranges() {
        let mut timeline = Timeline::default();
        let mut clip = media("talk", Kind::Video, 300);
        clip.sound = true;
        let steps = [Step::Use(wish(json!({"footage": "talk"})), clip)];
        apply(&mut timeline, &steps, 0, &mut 0).unwrap();
        let m_id = timeline.media[0].id.clone();
        let heard = HashMap::from([(
            m_id,
            vec![
                Word { text: "My".into(), start: 10, end: 18 },
                Word { text: "password".into(), start: 20, end: 40 },
                Word { text: "is".into(), start: 42, end: 50 },
                Word { text: "John".into(), start: 60, end: 72 },
                Word { text: "Doe".into(), start: 74, end: 90 },
            ],
        )]);
        // `do: bleep` with words matches them case-insensitively against what is heard.
        let command = json!({"do": "bleep", "words": ["Password", "john doe"], "style": "mute"});
        let wish: BleepWish = serde_json::from_value(command).unwrap();
        let step = Step::Bleep(wish, heard.clone());
        apply(&mut timeline, &[step], 1, &mut 0).unwrap();
        let bleeps = &timeline.items[0].bleeps;
        assert_eq!(bleeps.len(), 2, "{bleeps:?}");
        assert_eq!((bleeps[0].start, bleeps[0].end), (20, 40));
        assert_eq!((bleeps[1].start, bleeps[1].end), (60, 90));
        assert!(bleeps.iter().all(|bleep| bleep.style == BleepStyle::Mute));
        assert_eq!(timeline.frames(), 300, "a bleep never changes the length");

        // Explicit ranges are accepted the same way, and clearing removes them.
        let clear = json!({"do": "bleep", "ranges": [{"start": 100, "end": 120}], "style": "tone", "clear": true});
        let step = Step::Bleep(serde_json::from_value(clear).unwrap(), HashMap::new());
        apply(&mut timeline, &[step], 2, &mut 0).unwrap();
        assert_eq!(timeline.items[0].bleeps.len(), 1);
        assert_eq!((timeline.items[0].bleeps[0].start, timeline.items[0].bleeps[0].end), (100, 120));
        assert_eq!(timeline.items[0].bleeps[0].style, BleepStyle::Tone);
    }
}
