//! What the agents are told.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_library::ChosenTemplate;
use takeworks_prompts::{self as prompts, Kit, MentionScope, Mentionable, Studio, TemplatePart};
use takeworks_video::{Document, Language, Message, Video};

use crate::{Call, Reply, reply};

/// Fields most of these functions take.
#[derive(Deserialize)]
struct Input {
    video: Video,
    #[serde(default)]
    text: String,
    #[serde(default)]
    sources: String,
    #[serde(default)]
    part: String,
    #[serde(default)]
    footage_note: String,
}

pub(crate) fn call(name: &str, call: &Call) -> Option<Reply> {
    let about_video: Option<fn(&Studio, &Input) -> Reply> = match name {
        "script" => Some(|studio, input| {
            let narration = prompts::script(studio, &input.video)?;
            reply((narration.instructions, narration.sources))
        }),
        "listener" => Some(|studio, input| reply(prompts::listener(studio, &input.video, &input.text))),
        "checker" => Some(|studio, input| reply(prompts::checker(studio, &input.video, &input.sources, &input.text))),
        "report_language" => Some(|studio, input| reply(prompts::report_language(studio, &input.video))),
        "answer_format" => Some(|_, input| reply(prompts::answer_format(&input.video))),
        "draw" => Some(|studio, input| reply(prompts::draw(studio, &input.video, &input.footage_note))),
        "talk" => Some(|studio, input| reply(prompts::talk(studio, &input.video))),
        "keep_locked" => Some(|_, input| reply(prompts::keep_locked(&input.video))),
        "full_request" => Some(|studio, input| reply(studio.full_request(&input.video))),
        "video_seconds" => Some(|studio, input| reply(prompts::requested_seconds(studio, &input.video))),
        "is_promo" => Some(|studio, input| reply(prompts::is_promo(studio, &input.video))),
        "launch_pictures" => Some(|studio, input| reply(prompts::launch_pictures(studio, &input.video))),
        "kit" => Some(|studio, input| {
            let kit = if input.part == "story" { Kit::for_story } else { Kit::for_look };
            reply(kit(studio, &input.video).map_or("", Kit::id))
        }),
        _ => None,
    };
    if let Some(work) = about_video {
        return Some(call.studio().and_then(|studio| work(&studio, &call.read()?)));
    }
    Some(match name {
        "fixed_text" => fixed_text(call),
        "rewrite" | "fix_facts" | "edit_script" => change_script(name, call),
        "wants_3d" => wants_3d(call),
        "look_text" => look_text(call),
        "message_request" => message_request(call),
        "find_mentions" => find_mentions(call),
        "add_documents" => add_documents(call),
        "describe_mentions" => describe_mentions(call),
        "place_references" => place_references(call),
        "style_question" => style_question(call),
        "style_answer" => style_answer(call),
        _ => return None,
    })
}

/// Texts that other prompts contain.
fn fixed_text(call: &Call) -> Reply {
    reply(match call.input["name"].as_str().unwrap_or_default() {
        "IMAGE_RULE" => prompts::IMAGE_RULE,
        "PHOTO" => prompts::PHOTO_COMMAND,
        "GLOBE" => prompts::SATELLITE_NOTE,
        "SILENT" => prompts::SILENT_NOTE,
        other => return Err(format!("no text {other}").into()),
    })
}

fn change_script(name: &str, call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        instructions: String,
        text: String,
        #[serde(default)]
        wish: String,
        #[serde(default)]
        listener: Value,
        #[serde(default)]
        checker: Value,
        #[serde(default)]
        wrong: Value,
    }
    let Input { instructions, text, wish, listener, checker, wrong } = call.read()?;
    reply(match name {
        "rewrite" => prompts::rewrite(&instructions, &text, &listener, &checker),
        "fix_facts" => prompts::fix_facts(&instructions, &text, &wrong),
        _ => prompts::edit_script(&instructions, &text, &wish),
    })
}

fn wants_3d(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        text: String,
        templates: Vec<ChosenTemplate>,
        #[serde(default)]
        app_language: Language,
    }
    let Input { text, templates, app_language } = call.read()?;
    reply(prompts::wants_3d(&text, &templates, app_language))
}

fn look_text(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        template: ChosenTemplate,
    }
    reply(prompts::look_text(&call.studio()?, &call.read::<Input>()?.template))
}

fn message_request(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        message: Message,
        parts: Vec<String>,
        frame: String,
    }
    let Input { message, parts, frame } = call.read()?;
    let part = |name: &String| if name == "story" { TemplatePart::Story } else { TemplatePart::Look };
    let parts: Vec<TemplatePart> = parts.iter().map(part).collect();
    reply(prompts::message_request(&call.studio()?, &message, &parts, &frame))
}

fn find_mentions(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Project {
        id: String,
        name: String,
    }
    #[derive(Deserialize)]
    struct Input {
        text: String,
        videos: Vec<Mentionable>,
        projects: Vec<Project>,
    }
    let Input { text, videos, projects } = call.read()?;
    let projects: Vec<(String, String)> = projects.into_iter().map(|p| (p.id, p.name)).collect();
    reply(prompts::find_mentions(&text, &videos, &projects))
}

fn add_documents(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        documents: Option<Vec<Document>>,
        files: Value,
    }
    let Input { documents, files } = call.read()?;
    reply(prompts::add_documents(documents.unwrap_or_default(), &files))
}

fn describe_mentions(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        video: Video,
        videos: Option<Vec<String>>,
        documents: Option<Vec<String>>,
    }
    let Input { video, videos, documents } = call.read()?;
    let scope = match (&videos, &documents) {
        (Some(videos), Some(documents)) => MentionScope::Message { videos, documents },
        _ => MentionScope::All,
    };
    reply(prompts::describe_mentions(&call.studio()?, &video, scope))
}

fn place_references(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        video: Video,
        folder: PathBuf,
    }
    let Input { video, folder } = call.read()?;
    reply(prompts::place_references(&call.studio()?, &video, &folder)?)
}

fn style_question(call: &Call) -> Reply {
    reply(prompts::style_question(&call.read::<Input>()?.video, call.kept))
}

/// `null` when the answer cannot be used.
fn style_answer(call: &Call) -> Reply {
    let video = call.read::<Input>()?.video;
    let key = call.input["key"].as_str().unwrap_or_default();
    let read = prompts::remember_style_reading(&video, call.kept, key, &call.input["answer"])?;
    Ok(read.map_or(Value::Null, |read| json!(read)))
}
