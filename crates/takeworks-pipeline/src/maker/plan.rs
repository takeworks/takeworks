//! The agent chooses its own tools. There is no fixed way: for every video and every message it looks at the
//! request and at what is there, and says what to do and whether it wants to see a result before it goes on.
//! The app keeps the rules: what is missing is added, a check always comes before the end, and what costs money or
//! makes a file needs a click.

use std::{collections::BTreeMap, fmt::Write, sync::LazyLock};

use regex::Regex;
use serde_json::{Map, Value, json};
use takeworks_library::{ChosenTemplate, Template, add_templates, is_auto_pickable, skill_catalog, skill_name};
use takeworks_prompts::{list_footage, wants_3d};
use takeworks_sources::{Source, is_youtube, links};
use takeworks_video::{Language, Message, StepName, Taste, Video, Waiting};

use super::{Maker, Question, cut::clock, reset, talk::said_before};
use crate::{
    Error, Result, answer,
    text::{bare, counted, cut},
};

/// A tool the agent can choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Tool {
    FindSources,
    DownloadPart,
    PickSentences,
    CutAndJoin,
    DownloadFootage,
    PickShots,
    CutToBeat,
    PlaceText,
    WriteScript,
    UseGivenScript,
    RecordVoice,
    NoVoice,
    Draw,
    Check,
    Export,
}

/// Said about a link that is only given for its sound.
static FOR_MUSIC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:music|song|soundtrack|nhạc|bài hát)\b").unwrap());
/// Said when a link is explicitly named as the source of music rather than footage.
static MUSIC_SOURCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:\b(?:use\s+(?:the\s+)?|take\s+(?:the\s+)?|lấy\s+)?(?:music|song|soundtrack|nhạc|bài hát)\s+(?:from|in|at|of|từ|ở|của)\b|\b(?:music|song|soundtrack|nhạc|bài hát)\s*:\s*$)",
    )
    .unwrap()
});
/// Phrases that mention music/song as the beat or genre of the montage, not a music-only link.
static BEAT_PHRASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:music\s+video|beat\s+of\s+(?:my|the|this)\s+(?:song|music|track))\b").unwrap()
});
/// Said when the user explicitly refuses background music.
static NO_MUSIC: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:no|without|don't add|do not add|không|bỏ)\s+(?:background\s+)?(?:music|song|soundtrack|nhạc)\b",
    )
    .unwrap()
});

/// Whether a speech-cut request explicitly asks for background music under the footage.
pub(super) fn wants_music_on_cut(idea: &str) -> bool {
    FOR_MUSIC.is_match(idea) && !NO_MUSIC.is_match(idea)
}

/// A built-in music mood named directly in the request, such as "epic" or "tense".
pub(super) fn requested_mood(idea: &str) -> Option<&'static str> {
    let lower = idea.to_lowercase();
    MOODS.iter().find_map(|(mood, _)| {
        let pattern = format!(r"\b{mood}\b");
        Regex::new(&pattern).ok().is_some_and(|re| re.is_match(&lower)).then_some(*mood)
    })
}

/// The way of a video cut from a longer one by speech.
const CUT: [Tool; 4] = [Tool::DownloadPart, Tool::PickSentences, Tool::CutAndJoin, Tool::PlaceText];
/// The way of a montage cut from footage to the beat of a song.
const BEAT: [Tool; 4] = [Tool::DownloadFootage, Tool::PickShots, Tool::CutToBeat, Tool::PlaceText];
/// The way of a new video.
const NEW: [Tool; 4] = [Tool::FindSources, Tool::WriteScript, Tool::RecordVoice, Tool::Draw];
/// Helps [`Tool::Draw`] and has no step of its own.
const GLOBE: &str = "satellite_globe";
const ABOUT_GLOBE: &str = "Together with draw_visuals: a real satellite globe that flies from space down to a place, with true positions and distances. Use when WHERE a real place on Earth is matters to the story: a city, island, country, route, landmark. Not for a place only mentioned in passing.";
/// A text shorter than this is an idea, not a narration. Two short sentences are enough for a video of ten seconds.
pub(super) const SHORTEST_SCRIPT: usize = 40;
/// After this many failures the user is told.
const MOST_FAILURES: usize = 2;
/// Music moods the app can write, and what they fit.
const MOODS: [(&str, &str); 8] = [
    ("warm", "human, everyday, friendly"),
    ("bright", "upbeat, products, good news"),
    ("curious", "how things work, questions, science"),
    ("calm", "sleep, nature, reflection"),
    ("mystery", "unsolved, space, the deep"),
    ("tense", "danger, disasters, crime, countdowns"),
    ("epic", "history, huge scale, triumph"),
    ("groove", "relaxed, city, food, style"),
];

pub(super) fn is_mood(name: &str) -> bool {
    MOODS.iter().any(|(mood, _)| *mood == name)
}

impl Tool {
    const ALL: [Self; 15] = [
        Self::FindSources,
        Self::DownloadPart,
        Self::PickSentences,
        Self::CutAndJoin,
        Self::DownloadFootage,
        Self::PickShots,
        Self::CutToBeat,
        Self::PlaceText,
        Self::WriteScript,
        Self::UseGivenScript,
        Self::RecordVoice,
        Self::NoVoice,
        Self::Draw,
        Self::Check,
        Self::Export,
    ];

    /// Its name for agents and in files.
    fn id(self) -> &'static str {
        match self {
            Self::FindSources => "find_sources_tool",
            Self::DownloadPart => "download_segment",
            Self::PickSentences => "pick_sentences",
            Self::CutAndJoin => "cut_and_join",
            Self::DownloadFootage => "download_footage",
            Self::PickShots => "pick_shots",
            Self::CutToBeat => "cut_to_beat",
            Self::PlaceText => "place_text",
            Self::WriteScript => "write_script",
            Self::UseGivenScript => "use_given_script",
            Self::RecordVoice => "record_voice_tool",
            Self::NoVoice => "no_voice",
            Self::Draw => "draw_visuals",
            Self::Check => "self_check",
            Self::Export => "export_mp4",
        }
    }

    fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.id() == id)
    }

    /// The step it fills.
    fn step(self) -> StepName {
        match self {
            Self::FindSources | Self::DownloadPart | Self::DownloadFootage => StepName::Sources,
            Self::PickSentences | Self::PickShots | Self::WriteScript | Self::UseGivenScript => StepName::Script,
            Self::CutAndJoin | Self::CutToBeat | Self::RecordVoice | Self::NoVoice => StepName::Voice,
            Self::PlaceText | Self::Draw => StepName::Visuals,
            Self::Check => StepName::Check,
            Self::Export => StepName::Export,
        }
    }

    fn about(self) -> &'static str {
        match self {
            Self::FindSources => {
                "Search the web, or read an article or video link to GET CONTENT for a new narration. Use when the video states checkable things they did not give enough facts for. Skip for personal stories, fiction, encouragement, or a promo they already described."
            }
            Self::DownloadPart => {
                "Read what is said in ONE YouTube video they gave, find the part they mean, download its ORIGINAL PICTURE AND SOUND. Use when they want a speech clip, interview highlight, a time or minute, or the spoken points someone made."
            }
            Self::PickSentences => {
                "After download_segment. Listen word by word, choose the sentences to keep, drop stumbles and side talk. The voice is that of the people in the video."
            }
            Self::CutAndJoin => "After pick_sentences. Cut the original picture and sound to the chosen sentences.",
            Self::DownloadFootage => {
                "Download ORIGINAL PICTURE AND SOUND from all YouTube footage links they gave, in order. Use when they want a montage, music video, recap, or footage cut to the beat of a song (with real picture and optional original radio/video voices, no narrator)."
            }
            Self::PickShots => {
                "After download_footage. Detect shots locally, build contact sheets, hear spoken lines, and choose ordered chapters, shots, framing and short voice lines to fit the song's sections and drops."
            }
            Self::CutToBeat => {
                "After pick_shots. Cut every shot to the exact beat of the song at 30 fps, place the chosen voice lines in clear gaps or on drops, and mix song and voices."
            }
            Self::PlaceText => {
                "After cut_and_join or cut_to_beat. For a speech cut: titles, captions and summary board. For a beat montage: short captions of the voice lines and one credits line at the end. Those come by themselves, do not put them in \"instructions\". ONLY when they ask for extra graphics write that in \"instructions\"."
            }
            Self::WriteScript => "Write a NEW narration for a video made from scratch.",
            Self::UseGivenScript => {
                "ONLY when the request already contains a complete narration to read word for word. \"script\": that text copied exactly, without their instructions."
            }
            Self::RecordVoice => "Read the narration aloud and mix the music.",
            Self::NoVoice => "Instead of record_voice_tool when they clearly want no voice, only words and music.",
            Self::Draw => {
                "Draw and animate NEW pictures for the whole video. \"instructions\": what to remember while drawing, if anything."
            }
            Self::Check => "Photograph every scene and look for mistakes.",
            Self::Export => {
                "Export the file. The app does this when the person presses the button; no need to call it."
            }
        }
    }
}

/// One call the agent wants.
#[derive(Debug, Clone, PartialEq)]
struct Call {
    tool: Tool,
    input: Map<String, Value>,
    /// Whether it wants to see the result before it goes on.
    looks_after: bool,
}

impl Call {
    fn read(value: &Value, has_video_link: bool) -> Option<Self> {
        let tool = Tool::parse(value["tool"].as_str()?)?;
        let needs_link = CUT.contains(&tool) || BEAT.contains(&tool);
        (has_video_link || !needs_link).then(|| Self {
            tool,
            input: value["input"].as_object().cloned().unwrap_or_default(),
            looks_after: value["view"] == true,
        })
    }
}

/// Text directly introducing `link` (after the previous link or sentence boundary).
fn text_before_link<'a>(idea: &'a str, link: &str) -> &'a str {
    let before = idea.split(link).next().unwrap_or_default();
    let about = before.rsplit("http").next().unwrap_or_default();
    about.rsplit(['.', '!', '?', '\n', ';']).find(|part| part.contains(' ')).unwrap_or(about)
}

/// Whether `link` is only given as a music/soundtrack source, not visual footage.
fn is_music_only_link(idea: &str, link: &str) -> bool {
    let before = idea.split(link).next().unwrap_or_default();
    let after_prev = before.rsplit("http").next().unwrap_or_default();
    let clause = after_prev.rsplit(['.', '!', '?', '\n', ';']).next().unwrap_or(after_prev).trim();
    if clause.is_empty() || BEAT_PHRASE.is_match(clause) {
        return false;
    }
    MUSIC_SOURCE.is_match(clause)
}

/// The YouTube video a request is about.
pub(super) fn video_link(idea: &str) -> Option<String> {
    video_links(idea).into_iter().next()
}

/// The YouTube videos in a request, with those that are only given for their music last.
pub(super) fn video_links(idea: &str) -> Vec<String> {
    let mut found: Vec<String> = links(idea).into_iter().filter(|link| is_youtube(link)).collect();
    if found.len() > 1 {
        found.sort_by_cached_key(|link| FOR_MUSIC.is_match(text_before_link(idea, link)));
    }
    found
}

/// All YouTube footage links in a request, in order, excluding links given only for music.
pub(super) fn footage_links(idea: &str) -> Vec<String> {
    let all: Vec<String> = links(idea).into_iter().filter(|link| is_youtube(link)).collect();
    let kept: Vec<String> = all.iter().filter(|link| !is_music_only_link(idea, link)).cloned().collect();
    if kept.is_empty() { all } else { kept }
}

/// How much of each page the agent sees when it decides.
const GLIMPSE: usize = 400;

/// Only the planner needs the history of abandoned attempts to avoid repeating them.
fn state(video: &Video, sources: &[Source]) -> String {
    let mut text = message_state(video, sources);
    for failure in &video.failures {
        let _ = write!(text, "\n- Previous attempt, not current status. ERROR: {failure}");
    }
    text
}

fn current_failure(video: &Video) -> Option<&String> {
    video.failures.last().filter(|failure| {
        video.chosen_tools.iter().any(|(tool, step)| {
            !video.steps.is_done(*step) && failure.split_once(':').is_some_and(|(id, _)| id == tool)
        })
    })
}

fn message_state(video: &Video, sources: &[Source]) -> String {
    let mut lines = Vec::new();
    for (id, step) in video.chosen_tools.iter().filter(|(_, step)| video.steps.is_done(*step)) {
        let told = match step {
            StepName::Sources if id == Tool::DownloadFootage.id() => {
                format!("Downloaded {} footage source(s)", video.sources.len())
            }
            StepName::Sources if id == Tool::DownloadPart.id() => {
                let parts = video.parts.iter().map(|part| format!("{} to {}", clock(part.a), clock(part.b)));
                format!("Downloaded: {}", parts.collect::<Vec<_>>().join(", "))
            }
            StepName::Sources | StepName::Transcribe => {
                let pages = sources.iter().map(|page| {
                    let text = page.text.split_whitespace().collect::<Vec<_>>().join(" ");
                    format!("\n  - {} ({}): {}", cut(&page.title, 80), page.url, cut(&text, GLIMPSE))
                });
                format!(
                    "{} read, the script gets their full text:{}",
                    counted(sources.len(), "page"),
                    pages.collect::<String>()
                )
            }
            StepName::Script => format!("Narration: {}", cut(&video.script.join(" / "), 1500)),
            StepName::Voice => format!("{} seconds long", video.duration),
            StepName::Visuals => "Pictures are done".into(),
            StepName::Check if video.remaining_issues.is_empty() => "No mistakes found".into(),
            StepName::Check => video.remaining_issues.join("; "),
            StepName::Export => "File exported".into(),
        };
        lines.push(format!("- {id}: done. {told}"));
    }
    if lines.is_empty() { "- Nothing done yet.".into() } else { lines.join("\n") }
}

fn list_moods() -> String {
    MOODS.map(|(mood, fits)| format!("{mood} ({fits})")).join("; ")
}

/// Turns the calls into one task for every step, adds what is missing, and marks what has to be done again.
/// `is_in_request`: whether a text really is in what the user wrote.
fn arrange(video: &mut Video, calls: Vec<Call>, is_in_request: impl Fn(&str) -> bool) {
    let before: BTreeMap<StepName, String> =
        video.chosen_tools.iter().map(|(tool, step)| (*step, tool.clone())).collect();
    let done = before.iter().filter(|(step, _)| video.steps.is_done(**step));
    let mut tasks: BTreeMap<StepName, Tool> =
        done.filter_map(|(step, tool)| Some((*step, Tool::parse(tool)?))).collect();
    let mut asked: Vec<Call> = Vec::new();
    for call in calls {
        tasks.insert(call.tool.step(), call.tool);
        asked.retain(|other| other.tool != call.tool);
        asked.push(call);
    }

    let task = |step| tasks.get(&step).copied();
    let is_new = |step| task(step).is_some_and(|tool| NEW.contains(&tool) || tool == Tool::UseGivenScript);
    let is_beat = task(StepName::Script) == Some(Tool::PickShots)
        || task(StepName::Voice) == Some(Tool::CutToBeat)
        || task(StepName::Sources) == Some(Tool::DownloadFootage)
            && !is_new(StepName::Script)
            && !is_new(StepName::Visuals);
    let is_cut = !is_beat
        && (task(StepName::Script) == Some(Tool::PickSentences)
            || task(StepName::Visuals) == Some(Tool::PlaceText)
            || task(StepName::Voice) == Some(Tool::CutAndJoin)
            || task(StepName::Sources) == Some(Tool::DownloadPart)
                && !is_new(StepName::Script)
                && !is_new(StepName::Visuals));
    let way = if is_beat {
        BEAT
    } else if is_cut {
        CUT
    } else {
        NEW
    };
    for tool in way {
        let step = tool.step();
        if tool == Tool::FindSources && !tasks.contains_key(&step) {
            continue;
        }
        let fits = tasks.get(&step).is_some_and(|chosen| {
            if is_beat {
                BEAT.contains(chosen)
            } else if is_cut {
                CUT.contains(chosen)
            } else {
                NEW.contains(chosen) || matches!(chosen, Tool::UseGivenScript | Tool::NoVoice)
            }
        });
        if !fits {
            tasks.insert(step, tool);
        }
    }

    video.given_script = None;
    if tasks.get(&StepName::Script) == Some(&Tool::UseGivenScript) {
        let call = asked.iter().find(|call| call.tool == Tool::UseGivenScript);
        let given = call.map(|call| answer::text(&call.input, "script", usize::MAX)).unwrap_or_default();
        // what the agent adds by itself does not count
        if given.chars().count() >= SHORTEST_SCRIPT && is_in_request(&given) {
            video.given_script = Some(given);
        } else {
            tasks.insert(StepName::Script, Tool::WriteScript);
        }
    }
    // who gives a link wants what is behind it
    if !is_cut && !is_beat && !links(&video.idea).is_empty() && video.given_script.is_none() {
        tasks.insert(StepName::Sources, Tool::FindSources);
    }
    tasks.insert(StepName::Check, Tool::Check);
    tasks.insert(StepName::Export, Tool::Export);

    // reading the same request again would find the same pages
    let is_new = |call: &Call| call.tool != Tool::FindSources || !video.steps.is_done(StepName::Sources);
    let again: Vec<Tool> = asked.iter().filter(|call| is_new(call)).map(|call| call.tool).collect();
    // what was looked at once is not looked at again, or it could go round and round
    let looks = asked.iter().filter(|call| call.looks_after).map(|call| call.tool.step());
    let looks = looks.filter(|step| !matches!(step, StepName::Check | StepName::Export) && !video.steps.is_done(*step));
    let looks: Vec<StepName> = looks.collect();

    // once one task is another one, everything after it has to be done again
    let mut is_stale = false;
    for (&step, &tool) in &tasks {
        let is_done = video.steps.is_done(step);
        let is_other = before.get(&step).is_some_and(|old| old != tool.id());
        is_stale |= is_other || is_done && again.contains(&tool);
        if is_stale || !is_done {
            reset(video, &[step]);
        }
    }
    video.is_beat = is_beat;
    video.is_cut = is_cut;
    video.skip_sources = !tasks.contains_key(&StepName::Sources);
    video.silent = tasks.get(&StepName::Voice) == Some(&Tool::NoVoice);
    video.tools_chosen = true;
    video.chosen_tools = tasks.iter().map(|(step, tool)| (tool.id().to_owned(), *step)).collect();
    video.looks_after = looks;
    for call in &asked {
        let instructions = answer::text(&call.input, "instructions", 1500);
        if instructions.is_empty() {
            continue;
        }
        match call.tool {
            Tool::PlaceText => video.visual_instructions = vec![instructions],
            Tool::Draw => {
                video.instructions.retain(|known| *known != instructions);
                video.instructions.push(instructions);
            }
            Tool::PickSentences | Tool::PickShots => video.cut_instructions = Some(instructions),
            _ => {}
        }
    }
}

/// The skill the planner named, when it may pick one and the slug is a skill it may pick.
fn picked_skill<'a>(answer: &Map<String, Value>, templates: &'a [Template], may_pick: bool) -> Option<&'a Template> {
    let slug = answer.get("skill").and_then(Value::as_str).map(str::trim).filter(|slug| !slug.is_empty())?;
    may_pick.then(|| templates.iter().find(|template| template.slug == slug && is_auto_pickable(template)))?
}

/// Attaches a skill the planner picked on its own to a video that has none yet. Returns the names it goes by, or
/// `None` when a skill was already chosen, so a later plan never swaps it.
fn attach_skill(video: &mut Video, template: &Template, app: Language) -> Option<Vec<String>> {
    if !video.templates.is_empty() {
        return None;
    }
    let chosen = ChosenTemplate::from(template);
    let english = template.english.as_ref().and_then(|english| english["name"].as_str()).map(str::to_owned);
    let names: Vec<String> = [Some(skill_name(template, app.is_english())), Some(template.slug.clone()), english]
        .into_iter()
        .flatten()
        .filter(|name| !name.is_empty())
        .collect();
    video.templates = add_templates(std::mem::take(&mut video.templates), std::slice::from_ref(&chosen));
    video.use_3d |= wants_3d(&video.idea, &video.templates, app);
    for name in &names {
        if !video.first_templates.contains(name) {
            video.first_templates.push(name.clone());
        }
    }
    Some(names)
}

impl Maker {
    /// Everything the user asked for so far.
    pub(super) async fn full_request(&self) -> Result<String> {
        self.with_studio(|studio, video| Ok(studio.full_request(video))).await
    }

    /// The agent decides what to do next: at the start, when it wanted to see a result, and when a tool failed.
    pub(super) async fn plan(&self) -> Result<()> {
        if let Some(slug) = self.fill_in_skill_from_templates()? {
            return self.plan_fill_in(&slug).await;
        }
        let request = self.full_request().await?;
        let has_video_link = self.production.read(|video| video_link(&video.idea)).is_some();
        let footage = self.with_studio(|studio, video| {
            studio.library.scan_folders()?;
            Ok(list_footage(studio, video, video.shown_idea())?)
        });
        let footage = footage.await?;
        let video = self.video();
        let sources = self.read_sources()?;
        // one question at the very start is fine, after that the person wants to see the video
        let may_ask = !video.messages.iter().any(|message| message.from_agent.0);
        let app = self.app_language();
        let templates = self.with_library(|library| Ok(library.templates()?)).await?;
        // a skill the user tagged or a project set is never swapped for another, and cut and beat videos keep their way
        let may_pick = video.templates.is_empty() && !video.is_cut && !video.is_beat;
        let catalog = if may_pick { skill_catalog(&templates, app.is_english()) } else { String::new() };
        let prompt = plan_prompt(&video, &sources, &request, &footage, has_video_link, may_ask, app, &catalog);
        // without an answer the usual way is taken
        let answer = self.ask_if_possible(Question::short(120), &prompt).await;

        let mood = answer
            .get("music")
            .and_then(Value::as_str)
            .filter(|mood| is_mood(mood))
            .map(str::to_owned)
            .or_else(|| requested_mood(&request).map(str::to_owned));
        let wants_cut_music = wants_music_on_cut(&request);
        let sent = answer.get("calls").and_then(Value::as_array).cloned().unwrap_or_default();
        let calls: Vec<Call> = sent.iter().filter_map(|call| Call::read(call, has_video_link)).collect();
        let question = answer::text(&answer, "ask", 600);
        self.production.change(|video| {
            if let (Some(score), Some(mood)) = (&mut video.score, mood) {
                score.mood = Some(mood);
            }
            if wants_cut_music || video.music.as_ref().and_then(|music| music.code.as_deref()).is_some() {
                video.cut_music = true;
            }
            video.about_place |= sent.iter().any(|call| call["tool"] == GLOBE);
        });
        if calls.is_empty() {
            if may_ask && !question.is_empty() {
                self.production.change(|video| video.waiting = Some(Waiting::Start));
                self.say(question);
                return Ok(());
            }
            if let Some(failure) = current_failure(&video) {
                if failure.starts_with(Tool::Draw.id()) {
                    // it is drawn again as it was planned, until it failed too often
                    return Ok(());
                }
                return Err(Error::Step(failure.clone()));
            }
        }
        let request = bare(&request);
        self.production.change(|video| arrange(video, calls, |text| request.contains(&bare(text))));
        let mut picked = None;
        if let Some(template) = picked_skill(&answer, &templates, may_pick) {
            picked = self.production.change(|video| attach_skill(video, template, app).map(|names| names[0].clone()));
            if picked.is_some() {
                self.keep_frame_of_template().await?;
            }
        }
        let mut said = answer::text(&answer, "say", 600).replace('—', ",");
        if let Some(name) = picked.filter(|name| !said.to_lowercase().contains(&name.to_lowercase())) {
            let note = if video.talk_language(app).is_english() {
                format!("Using the {name} skill.")
            } else {
                format!("Mình dùng skill {name}.")
            };
            said = if said.is_empty() { note } else { format!("{said} {note}") };
        }
        if !said.is_empty() {
            self.say(said);
        }
        Ok(())
    }

    /// A step failed. The agent sees why and may choose another way. False: the user has to know.
    pub(super) fn may_plan_again(&self, step: StepName, error: &Error) -> bool {
        if matches!(step, StepName::Check | StepName::Export) || !error.is_for_user() {
            return false;
        }
        self.production.change(|video| {
            let Some((tool, _)) = video.chosen_tools.iter().find(|(_, filled)| *filled == step) else { return false };
            // The picker already handles correctable replies. Replanning cannot supply missing footage or intent.
            if tool == Tool::PickShots.id() && matches!(error, Error::Refused(_)) {
                return false;
            }
            video.failures.push(format!("{tool}: {}", cut(&error.to_string(), 300)));
            if video.failures.len() > MOST_FAILURES {
                return false;
            }
            reset(video, &[step]);
            true
        })
    }

    /// The tools for a message about a video that exists, each with the part of the message for it. `None`: the
    /// agent did not answer. `request` is the message with everything that came with it.
    pub(super) async fn choose_for_message(
        &self,
        message: Option<&Message>,
        request: &str,
    ) -> Result<Option<Map<String, Value>>> {
        // Before submission only learn_skill can take over. Even queuing an ordinary
        // message can interrupt drawing or accept a review, so decide before either.
        let Some(message) = message else {
            return Ok(self.desk.skill_tool(request, Some(&self.video())).await);
        };
        let full = cut(&self.full_request().await?, 3000);
        let video = self.video();
        let before = said_before(&video, message.at);
        // "the second one" is about a voice when the voices were just named
        let words_of_all = format!("{before}{request}").to_lowercase();
        let about = |words: &str| Regex::new(words).is_ok_and(|words| words.is_match(&words_of_all));
        let (mut voices, mut tracks) = (Vec::new(), Vec::new());
        let asks_music = about("nhạc|music|song|bài hát|soundtrack");
        let asks_voice = !video.is_cut
            && !video.is_beat
            && !video.recorded
            && !video.voice_swapped
            && about("giọng|thuyết minh|lời đọc|đọc lời|voice|narrat");
        let asks_style = message.templates.is_empty()
            && about(
                r"\b(?:skill|skills|style|styles|template|templates|theme|phong cách|kiểu|mẫu)\b|\b(?:change|switch|try|different|another|new)\s+(?:the\s+)?look\b",
            );
        if asks_voice {
            voices = self.desk.host.voices(video.language().is_english()).await.unwrap_or_default();
            voices.truncate(40);
        }
        let (mut skills, mut skill_slugs) = (String::new(), Vec::new());
        if asks_style {
            let english = self.app_language().is_english();
            let templates = self.with_library(|library| Ok(library.templates()?)).await?;
            skill_slugs = templates.iter().filter(|t| is_auto_pickable(t)).map(|t| t.slug.clone()).collect();
            skills = skill_catalog(&templates, english);
        }
        if asks_music || video.is_beat {
            tracks = self.with_library(|library| Ok(library.tracks()?)).await?;
            tracks.truncate(60);
        }
        let has_free_voice = !video.language().is_english();
        let mut tools: Vec<(&str, String)> = vec![(
            "answer",
            "What you say to them. Nothing needs changing: a real answer to what they asked, true to the state above. Together with other tools: one short sentence on what you are about to do. Never only that you noted or understood it."
                .into(),
        )];
        if video.is_beat {
            tools.extend([
                ("recut", "Change the beat montage from the footage ALREADY downloaded: faster or slower cuts, drop or swap shots, change framing, add or change voice lines (such as 'slower cuts', 'drop the crowd shot', 'another line for the landing'), captions off or size.".into()),
                ("download_footage", "They gave new footage links or want another part of the original videos downloaded. Write what to download.".into()),
                ("edit_visuals", "Change or add graphics, titles, colours or overlays on top of the montage.".into()),
                ("redo", "They no longer want a beat montage, but a newly drawn video with a narrator.".into()),
            ]);
            if asks_music {
                let list: Vec<_> = tracks.iter().map(|t| json!({"code": t.code, "name": t.name})).collect();
                tools.push(("change_music", format!("Change the song or music mood for the beat montage. Write the id of the track, or the mood of a new piece the app writes: {}, or \"auto\" for a new piece in any mood. Tracks: {}", MOODS.map(|(mood, fits)| format!("{mood} ({fits})")).join(", "), json!(list))));
            }
        } else if video.is_cut {
            tools.extend([
                ("recut", "Choose sentences again from the part ALREADY downloaded: shorter, longer, drop or add sentences, change titles, caption words, captions off, caption size, summary board.".into()),
                ("download_segment", "They want another part of the original that is not in what was downloaded. Write which part to find.".into()),
                ("edit_visuals", "Change or add pictures on the cut: illustrations, zooms, colours, moving words, inserted explainer scenes, effects.".into()),
                ("redo", "They no longer want the cut, but a newly drawn video with a narrator.".into()),
            ]);
            if asks_music {
                let list: Vec<_> = tracks.iter().map(|t| json!({"code": t.code, "name": t.name})).collect();
                tools.push(("change_music", format!("Add or change background music under the cut. Write the id of the track, or the mood of a new piece the app writes: {}, or \"auto\" for a new piece in any mood. Tracks: {}", MOODS.map(|(mood, fits)| format!("{mood} ({fits})")).join(", "), json!(list))));
            }
        } else {
            tools.extend([
                ("edit_script", "Rewrite, add, remove or change sentences that are SPOKEN. Mentioning a sentence only to point at a picture does not count.".into()),
                ("edit_visuals", "Change scenes, colours, movement, words on screen, captions, sound effects.".into()),
                ("find_sources_tool", "Look something up online. Write what to look up in one sentence.".into()),
            ]);
            if asks_voice && (has_free_voice || !voices.is_empty()) {
                let free = if has_free_voice {
                    ", or \"free\" for the free Vietnamese voice on this computer (use this when enabling narration without a specific name)"
                } else {
                    ""
                };
                tools.push((
                    "change_voice",
                    format!("Enable narration even for a silent video, change who reads, or use \"off\" to disable narration. Write the id of the best voice{free}. Voices: {}", json!(voices)),
                ));
            }
            if asks_music {
                let list: Vec<_> = tracks.iter().map(|t| json!({"code": t.code, "name": t.name})).collect();
                tools.push(("change_music", format!("Change the background music. Write the id of the track, or the mood of a new piece the app writes: {}, or \"auto\" for a new piece in any mood. Tracks: {}", MOODS.map(|(mood, fits)| format!("{mood} ({fits})")).join(", "), json!(list))));
            }
            if video_link(&video.idea).is_some() {
                tools.push((
                    "cut_from_source",
                    "They want the video cut from the original in the link instead of the drawn version.".into(),
                ));
            }
        }
        if !skills.is_empty() {
            tools.push((
                "use_skill",
                format!(
                    "Switch this video to another whole skill (style) when the person clearly asks for a different style or names one. Write the slug of ONE skill from the list below. Leave it out when they only ask about the current style, or when the message already has a #skill. Skills:\n{skills}"
                ),
            ));
        }
        if message.from_user.0 && !message.text.is_empty() {
            tools.push(("remember", "NOT a task; add it ALONGSIDE another tool. Only when this message reveals a lasting taste that surely fits all their later videos, such as a phrase they hate, always short sentences, a colour they dislike. One short general sentence in the language they write in, with no scene or detail of this video. If it only fixes this video, is a one-time change of style, or is already in their STYLE, leave this key out.".into()));
        }
        let state = if video.chosen_tools.is_empty() {
            format!("- Narration: {}", cut(&video.script.join(" / "), 1500))
        } else {
            message_state(&video, &self.read_sources()?)
        };
        let list: String = tools.iter().map(|(name, about)| format!("- {name}: {about}\n")).collect();
        let language = video.talk_language(self.app_language()).name();
        let prompt = format!(
            r#"You are an agent that makes videos. This one was requested as: <request>{full}</request>
State:
{state}

{before}The person just wrote:
<message>{request}</message>
Choose the tools that do EXACTLY what this message asks, nothing more. Several are fine. Tools:
{list}How to think
- Read the message together with the conversation. When they agree to something you offered, pick one of your choices or answer your question, DO that now: choose its tool and write out in full what it means, because whoever does the work sees only your words.
- "answer" alone ends your turn and nothing happens after it. So "I will", "let me" or "now I" (Vietnamese "mình sẽ", "để mình") is only allowed there when the tool that does it is in this same JSON. When they only ask what you think, say what you COULD change (Vietnamese "mình có thể") and leave the choice to them.
- When they leave it to you, or say it is not good without saying how, decide yourself what would improve it most and write that concretely in the tool. Ask only when a wrong guess would ruin what they have, and then ask one question with an example.
JSON: keys are tool names, values are strings: the part of the request meant for that tool, keeping their meaning, their details and their language. Example {{"edit_visuals": "..."}}. Write "answer" in {language}."#
        );
        let Ok(Some(answer)) = self.ask_object(Question::short(90), &prompt).await else { return Ok(None) };
        let known = |name: &str| tools.iter().any(|(tool, _)| *tool == name);
        let mut chosen: Map<String, Value> = Map::new();
        for name in answer.keys().filter(|name| known(name)) {
            let wish = answer::text(&answer, name, 2000);
            if !wish.is_empty() {
                chosen.insert(name.clone(), wish.into());
            }
        }
        if let Some(taste) = chosen.remove("remember") {
            self.offer_to_remember(message, taste.as_str().unwrap_or_default());
        }
        let is_voice =
            |id: &str| id == "off" || voices.iter().any(|voice| voice.id == id) || id == "free" && has_free_voice;
        let is_music = |code: &str| code == "auto" || is_mood(code) || tracks.iter().any(|track| track.code == code);
        let is_skill = |slug: &str| skill_slugs.iter().any(|known| known == slug);
        let keeps = |name: &str, fits: &dyn Fn(&str) -> bool| chosen.get(name).and_then(Value::as_str).is_none_or(fits);
        let (keeps_voice, keeps_music, keeps_skill) =
            (keeps("change_voice", &is_voice), keeps("change_music", &is_music), keeps("use_skill", &is_skill));
        if !keeps_voice {
            chosen.remove("change_voice");
        }
        if !keeps_music {
            chosen.remove("change_music");
        }
        if !keeps_skill {
            chosen.remove("use_skill");
        }
        Ok(Some(chosen).filter(|chosen| !chosen.is_empty()))
    }

    /// Offers to keep a taste for later videos, below the message that showed it.
    fn offer_to_remember(&self, message: &Message, taste: &str) {
        let taste = cut(&taste.replace('—', ",").split_whitespace().collect::<Vec<_>>().join(" "), 200);
        self.production.change(|video| {
            let known = video.style.iter().flat_map(|style| style.rules.iter().chain(&style.shared));
            if taste.is_empty() || known.map(|rule| rule.to_lowercase()).any(|rule| rule == taste.to_lowercase()) {
                return;
            }
            #[expect(clippy::float_cmp, reason = "it is the same number")]
            if let Some(message) = video.messages.iter_mut().find(|other| other.at == message.at) {
                message.remember = Some(Taste { text: taste, st: "ask".into(), ..Taste::default() });
            }
        });
    }
}

#[expect(clippy::too_many_arguments, reason = "each argument is one part of the planning prompt")]
fn plan_prompt(
    video: &Video,
    sources: &[Source],
    request: &str,
    footage: &str,
    has_video_link: bool,
    may_ask: bool,
    app: takeworks_video::Language,
    skills: &str,
) -> String {
    let templates = video.templates.iter().map(|template| {
        let mut line = template.name.clone();
        if !template.story.is_empty() {
            let _ = write!(line, " ({})", cut(&template.story, 200));
        }
        if !template.captions.is_empty() {
            line += " (caption style, the app applies it, leave it out of instructions)";
        } else if !template.rules.is_empty() {
            line += " (layout rule, already passed on, leave it out of instructions)";
        }
        line
    });
    let templates = templates.collect::<Vec<_>>().join("; ");
    let templates = if templates.is_empty() { templates } else { format!("They chose templates: {templates}") };
    let skills = if skills.trim().is_empty() {
        String::new()
    } else {
        format!(
            "\nSkills you may pick on your own for the whole video, one line each (slug: name. description [clock: seconds] [type] [needs: what the user has to bring]):\n{skills}Pick at most ONE skill that clearly fits this video and write its slug as \"skill\". Respect [needs]: never pick a skill that needs footage, files, screenshots, links or facts the request does not provide. Prefer null over a weak match, and leave \"skill\" out when they already chose a skill.\n"
        )
    };
    let skill_json = if skills.is_empty() { "" } else { r#", "skill": null"# };
    let usable =
        |tool: &Tool| *tool != Tool::Export && (has_video_link || !(CUT.contains(tool) || BEAT.contains(tool)));
    let tools: String =
        Tool::ALL.into_iter().filter(usable).map(|tool| format!("- {}: {}\n", tool.id(), tool.about())).collect();
    let mut hint = String::new();
    if has_video_link {
        let _ = write!(
            hint,
            " There is at least one YouTube link: use download_footage -> pick_shots -> cut_to_beat -> place_text when they want a montage, music video, recap, or cuts on the beat (especially with several links, a song, or original radio voices). Use download_segment -> pick_sentences -> cut_and_join -> place_text when they want a speech clip, interview highlight, a time or minute, 'make this video' ('làm video này'), 'the part' ('đoạn'), or spoken points from one video. Use find_sources_tool -> write_script -> record_voice_tool -> draw_visuals when they want 'explain' ('giải thích'), 'retell' ('kể lại'), 'animation' ('hoạt hình'), or a newly drawn video. If cut vs new readings are equal, cut the original, and mention in say that they can ask for a drawn version."
        );
    }
    if video.music.as_ref().and_then(|music| music.code.as_deref()).is_some() {
        hint += " They already attached their own song as the music for this video.";
    }
    let (asking, ask) = if may_ask {
        (
            "They want to see a video, not to answer questions. Leave \"ask\" empty, except when there is no subject at all, or the video is about their own product, person or event and they told you nothing about it. Then leave \"calls\" empty and ask one short question in \"ask\", in the language of \"say\".",
            r#", "ask": """#,
        )
    } else {
        ("Never ask them anything and never wait for them: decide yourself and go on.", "")
    };
    let language = video.talk_language(app).name();
    format!(
        r#"You are an agent that makes videos. You have the tools below and decide YOURSELF which to use. There is no standard pipeline: call only what this request really needs.
<request>
{request}
</request>
{footage}{templates}{skills}
State:
{}

Tools:
{tools}- {GLOBE}: {ABOUT_GLOBE}

How to think
- Do they want to see the actual people and pictures of the original video, or a NEW video that retells, explains or illustrates? Read their words closely.{hint}
- The order in "calls" is the order they run. When you need to see a result before you know the next step, set "view": true and the app asks you again. If the path is clear, leave it out, it is faster.
- After an ERROR line, take another way; never repeat the same call. If no way is left, take the simplest version of the video that still works.
- No reference, example or source? Think it up yourself: choose the angle, the story and the look, tell them in "say" what you chose, and go on. They can change it afterwards.
- When a search found nothing, go on without it: use what they wrote and what is commonly known, and leave out numbers, dates, quotes and claims you cannot support.
- {asking}
- "music": the mood of the background music the app will write, the one that fits this subject best: {}.
- "say": one or two plain {language} sentences telling them what you understood and how you will do it. No tool names, no em dashes, no questions.
JSON: {{"say": "...", "calls": [{{"tool": "...", "input": {{"instructions": ""}}, "view": false}}], "music": "..."{skill_json}{ask}}}"#,
        state(video, sources),
        list_moods()
    )
}

#[cfg(test)]
mod tests {
    use takeworks_video::{StepState, Steps};

    use super::*;

    fn video(idea: &str) -> Video {
        Video { idea: idea.into(), steps: Steps::new(StepName::USUAL), ..Video::default() }
    }

    fn call(tool: &str, input: Value, looks_after: bool) -> Call {
        Call::read(&json!({"tool": tool, "input": input, "view": looks_after}), true).unwrap()
    }

    fn plan(video: &mut Video, calls: Vec<Call>) -> Vec<String> {
        arrange(video, calls, |text| text.starts_with("In the request"));
        video.chosen_tools.iter().map(|(tool, _)| tool.clone()).collect()
    }

    #[test]
    fn what_is_missing_is_added() {
        let mut new = video("why cats purr");
        assert_eq!(
            plan(&mut new, Vec::new()),
            ["write_script", "record_voice_tool", "draw_visuals", "self_check", "export_mp4"]
        );
        assert!(new.skip_sources && !new.is_cut && new.tools_chosen);
        let calls = vec![call("find_sources_tool", json!({}), true), call("no_voice", json!({}), false)];
        let tools = plan(&mut new, calls);
        assert_eq!(tools[..4], ["find_sources_tool", "write_script", "no_voice", "draw_visuals"]);
        assert!(new.silent && !new.skip_sources);
        assert_eq!(new.looks_after, [StepName::Sources]);
    }

    #[test]
    fn a_link_given_for_its_music_is_not_what_is_cut() {
        let (song, talk) =
            ("https://www.youtube.com/watch?v=sssssssssss", "https://www.youtube.com/watch?v=ttttttttttt");
        for request in [
            format!(
                "Find one moment. Use the music from this video quietly under his voice: {song} . Source interview: {talk}"
            ),
            format!("cut the best part of {talk} and use the song from {song}"),
            format!("Lấy nhạc ở {song}, cắt đoạn hay nhất của {talk}"),
        ] {
            assert_eq!(video_links(&request), [talk, song], "{request}");
        }
        assert_eq!(video_link(&format!("cut this music video {song}")).as_deref(), Some(song));
        assert_eq!(video_links(&format!("{song} {talk}")), [song, talk], "nothing said, so as written");
    }

    #[test]
    fn message_after_montage_does_not_blame_an_abandoned_source_search() {
        let mut beat = video("Make a montage https://youtu.be/aaaaaaaaaaa");
        beat.failures.push("find_sources_tool: almost no speech".into());
        plan(&mut beat, vec![call("pick_shots", json!({}), false)]);
        assert!(current_failure(&beat).is_none());
        beat.failures.push("pick_shots: earlier attempt".into());
        assert!(current_failure(&beat).is_some());
        for step in [StepName::Sources, StepName::Script, StepName::Voice, StepName::Visuals, StepName::Check] {
            beat.steps.get(step).state = StepState::Done;
        }
        assert!(current_failure(&beat).is_none());
        let message = message_state(&beat, &[]);
        assert!(message.contains("cut_to_beat: done"));
        assert!(!message.contains("speech") && !message.contains("earlier attempt"));
        assert!(state(&beat, &[]).contains("find_sources_tool: almost no speech"));
    }

    #[test]
    fn a_beat_montage_gets_the_whole_beat_way() {
        let mut beat = video(
            "Make a 35s vertical montage of Apollo 11 cut to the beat of my song https://youtu.be/aaaaaaaaaaa https://youtu.be/bbbbbbbbbbb",
        );
        let calls = vec![
            call("download_footage", json!({}), false),
            call("pick_shots", json!({"instructions": "chronological launch to landing"}), false),
        ];
        let tools = plan(&mut beat, calls);
        assert_eq!(tools[..4], ["download_footage", "pick_shots", "cut_to_beat", "place_text"]);
        assert!(beat.is_beat && !beat.is_cut);
        assert_eq!(beat.cut_instructions.as_deref(), Some("chronological launch to landing"));
        assert!(Call::read(&json!({"tool": "cut_to_beat"}), false).is_none(), "no video link");
    }

    #[test]
    fn footage_links_keep_order_and_drop_music_only_links() {
        let (a, b, c, song) = (
            "https://www.youtube.com/watch?v=aaaaaaaaaaa",
            "https://www.youtube.com/watch?v=bbbbbbbbbbb",
            "https://www.youtube.com/watch?v=ccccccccccc",
            "https://www.youtube.com/watch?v=sssssssssss",
        );
        let prompt = format!("Make a 35s montage cut to the beat of my song. Use original voices. {a} {b} {c}");
        assert_eq!(footage_links(&prompt), [a, b, c]);
        let with_music = format!("Make a montage from {a} and {b}. Use the music from {song}.");
        assert_eq!(footage_links(&with_music), [a, b]);
        let music_first = format!("Lấy nhạc ở {song}, cắt montage từ {a} và {b}");
        assert_eq!(footage_links(&music_first), [a, b]);
        let music_vid = format!("Cut this music video {song}");
        assert_eq!(footage_links(&music_vid), [song]);
    }

    #[test]
    fn a_cut_gets_the_whole_way_of_a_cut() {
        let mut cut = video("cut the part about sleep https://www.youtube.com/watch?v=aaaaaaaaaaa");
        let calls = vec![
            call("download_segment", json!({}), false),
            call("pick_sentences", json!({"instructions": "only the jokes"}), false),
        ];
        let tools = plan(&mut cut, calls);
        assert_eq!(tools[..4], ["download_segment", "pick_sentences", "cut_and_join", "place_text"]);
        assert!(cut.is_cut);
        assert_eq!(cut.cut_instructions.as_deref(), Some("only the jokes"));
        assert!(Call::read(&json!({"tool": "cut_and_join"}), false).is_none(), "there is nothing to cut");
    }

    #[test]
    fn a_link_is_always_read_and_a_given_text_has_to_be_there() {
        let mut linked = video("explain https://example.com/article");
        assert_eq!(plan(&mut linked, Vec::new())[0], "find_sources_tool");
        let long = |start: &str| json!({"script": format!("{start} {}", "word ".repeat(40))});
        let given = vec![call("use_given_script", long("In the request"), false)];
        assert_eq!(plan(&mut linked, given)[0], "use_given_script");
        assert!(linked.given_script.is_some());
        let mut brief = video("Read this as written");
        let words = json!({"script": "In the request. Bees dry honey until no water is left."});
        let given = vec![call("use_given_script", words, false)];
        assert!(
            plan(&mut brief, given).iter().any(|tool| *tool == "use_given_script"),
            "two sentences are a narration"
        );
        let invented = vec![call("use_given_script", long("Invented"), false)];
        assert_eq!(plan(&mut linked, invented)[..2], ["find_sources_tool", "write_script"]);
        assert!(linked.given_script.is_none());
    }

    #[test]
    fn a_page_that_was_read_is_not_read_again() {
        let mut linked = video("introduce https://example.com/");
        let look = || vec![call("find_sources_tool", json!({}), true)];
        plan(&mut linked, look());
        assert_eq!(linked.looks_after, [StepName::Sources]);

        linked.steps.get(StepName::Sources).state = StepState::Done;
        linked.looks_after.clear();
        let page = Source { url: "https://example.com/".into(), title: "Example".into(), text: "Finds  apps.".into() };
        assert!(state(&linked, &[page]).contains("Example (https://example.com/): Finds apps."));

        plan(&mut linked, look());
        assert!(linked.steps.is_done(StepName::Sources) && linked.looks_after.is_empty());
    }

    #[test]
    fn speech_cut_music_request_and_mood_are_detected() {
        assert!(wants_music_on_cut("Cut the best 30 seconds with epic music https://youtu.be/abc"));
        assert!(!wants_music_on_cut("Cut the best 30 seconds https://youtu.be/abc"));
        assert!(!wants_music_on_cut("Cut this clip with no background music https://youtu.be/abc"));
        assert_eq!(requested_mood("Cut with epic music"), Some("epic"));
        assert_eq!(requested_mood("Make it tense and fast"), Some("tense"));
        assert_eq!(requested_mood("Cut this interview"), None);
    }

    #[test]
    fn another_tool_makes_everything_after_it_stale() {
        let mut video = video("why cats purr");
        plan(&mut video, Vec::new());
        for step in [StepName::Script, StepName::Voice, StepName::Visuals] {
            video.steps.get(step).state = StepState::Done;
        }
        plan(&mut video, Vec::new());
        assert!(video.steps.is_done(StepName::Visuals), "nothing changed");
        plan(&mut video, vec![call("no_voice", json!({}), false)]);
        assert!(video.steps.is_done(StepName::Script));
        assert!(!video.steps.has_begun(StepName::Voice) && !video.steps.has_begun(StepName::Visuals));
    }

    fn skill(slug: &str, name: &str) -> Template {
        Template {
            slug: slug.into(),
            name: name.into(),
            description: "A look".into(),
            look: "Chalk on a board".into(),
            ..Template::default()
        }
    }

    fn named(slug: &str) -> Map<String, Value> {
        json!({"skill": slug}).as_object().unwrap().clone()
    }

    #[test]
    fn the_planner_may_pick_only_a_listed_skill_and_only_when_it_may() {
        let rule =
            Template { slug: "safezone".into(), name: "SafeZone".into(), rules: "x".into(), ..Template::default() };
        let all = vec![skill("chalkboard", "Chalkboard"), rule];
        assert_eq!(picked_skill(&named("chalkboard"), &all, true).map(|t| t.slug.as_str()), Some("chalkboard"));
        assert!(picked_skill(&named("unknown"), &all, true).is_none(), "unknown slug is ignored");
        assert!(picked_skill(&named("safezone"), &all, true).is_none(), "a rule-only skill is never picked");
        assert!(picked_skill(&named("chalkboard"), &all, false).is_none(), "tagged already, or a cut or beat video");
        assert!(picked_skill(&json!({"skill": null}).as_object().unwrap().clone(), &all, true).is_none());
        assert!(picked_skill(&Map::new(), &all, true).is_none());
    }

    #[test]
    fn a_picked_skill_is_attached_without_overwriting_a_chosen_one() {
        let template = skill("chalkboard", "Chalkboard");
        let mut fresh = video("a lesson about fractions");
        assert_eq!(attach_skill(&mut fresh, &template, Language::English).unwrap(), ["Chalkboard", "chalkboard"]);
        assert_eq!(fresh.templates.len(), 1);
        assert_eq!(fresh.templates[0].slug, "chalkboard");
        assert_eq!(fresh.templates[0].look, "Chalk on a board");
        assert_eq!(fresh.first_templates, ["Chalkboard", "chalkboard"]);
        assert!(!fresh.use_3d);

        let mut tagged = video("a lesson about fractions");
        tagged.templates.push(ChosenTemplate {
            slug: "promo".into(),
            name: "Promo".into(),
            look: "Bright".into(),
            ..ChosenTemplate::default()
        });
        assert!(attach_skill(&mut tagged, &template, Language::English).is_none());
        assert_eq!(tagged.templates.len(), 1);
        assert_eq!(tagged.templates[0].slug, "promo");
    }

    #[test]
    fn a_skill_with_a_3d_look_turns_3d_on() {
        let mut template = skill("solid", "Solid");
        template.look = "Bold 3D solids that float".into();
        let mut video = video("explain gravity");
        assert!(!video.use_3d);
        attach_skill(&mut video, &template, Language::English);
        assert!(video.use_3d);
    }

    #[test]
    fn the_skill_catalog_is_offered_only_when_it_may_pick() {
        let empty = video("a promo for my app");
        let catalog = "- promo: Promo. Sell something\n";
        let prompt = plan_prompt(&empty, &[], "a promo for my app", "", false, false, Language::English, catalog);
        assert!(prompt.contains("- promo: Promo. Sell something"), "{prompt}");
        assert!(prompt.contains("Pick at most ONE skill") && prompt.contains(r#""skill": null"#), "{prompt}");
        let prompt = plan_prompt(&empty, &[], "a promo for my app", "", false, false, Language::English, "");
        assert!(!prompt.contains("Skills you may pick") && !prompt.contains(r#""skill""#), "{prompt}");
    }
}
