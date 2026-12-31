//! Titles, languages, lengths and numbers.

use serde::Deserialize;
use takeworks_video::{
    Frame, Language, Video, cut_title, first_title, replies, requested_seconds, split_sentences, spoken_numbers,
    unique_title,
};

use crate::{Call, Reply, reply};

#[derive(Deserialize)]
struct Text {
    text: String,
    #[serde(default)]
    max: Option<usize>,
    #[serde(default)]
    app_language: Language,
}

pub(crate) fn call(name: &str, call: &Call) -> Option<Reply> {
    Some(match name {
        "slug" => with_text(call, |t| reply(takeworks_library::slug(&t.text))),
        "cut_title" => with_text(call, |t| reply(cut_title(&t.text, t.max.unwrap_or(60)))),
        "first_title" => with_text(call, |t| reply(first_title(&t.text))),
        "requested_seconds" => with_text(call, |t| reply(requested_seconds(&t.text))),
        "requested_frame" => with_text(call, |t| reply(Frame::requested(&t.text).map(|frame| frame.code))),
        "split_sentences" => with_text(call, |t| reply(split_sentences(&t.text))),
        "video_language" => with_text(call, |t| reply(Language::for_video(&t.text, t.app_language))),
        "unique_title" => unique(call),
        "talk_language" => talk_language(call),
        "spoken_numbers" => numbers(call),
        "replies" => reply(replies(&call.input["choices"])),
        _ => return None,
    })
}

fn with_text(call: &Call, work: impl FnOnce(Text) -> Reply) -> Reply {
    work(call.read()?)
}

fn unique(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        title: String,
        taken: Vec<String>,
    }
    let Input { title, taken } = call.read()?;
    reply(unique_title(&title, &taken))
}

fn talk_language(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        video: Video,
        #[serde(default)]
        app_language: Language,
    }
    let Input { video, app_language } = call.read()?;
    reply(video.talk_language(app_language))
}

fn numbers(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        text: String,
        language: Language,
    }
    let Input { text, language } = call.read()?;
    reply(spoken_numbers(&text, language))
}
