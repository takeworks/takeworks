//! Hand edits, captions and looks.

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::{Value, json};
use takeworks_library::ChosenTemplate;
use takeworks_page::{
    captions::{self, Caption, CaptionStyle, Markup},
    copy_fonts, edits,
    looks::{self, Look},
};
use takeworks_video::{CutNarration, Edit, Sentence, Video};

use crate::{Call, Reply, reply};

/// Folder with fonts and scripts next to a page.
const PAGE_ASSETS: &str = "kit";

pub(crate) fn call(name: &str, call: &Call) -> Option<Reply> {
    Some(match name {
        "remove_edits" => with_page(call, |page| edits::remove(&page)),
        "attach_edits" => attach_edits(call),
        "check_edits" => check_edits(call),
        "describe_edits" => describe_edits(call),
        "video_captions" => {
            with_video(call, |video, templates| json!(CaptionStyle::of_video(video, templates).map(CaptionStyle::id)))
        }
        "template_captions" => with_template(call, |t, templates| {
            json!(CaptionStyle::of_template(&t.slug, &t.captions, templates).map(CaptionStyle::id))
        }),
        "split_caption" => split(call),
        "caption_elements" => elements(call),
        "caption_css" => caption_css(call),
        "attach_captions" => attach_captions(call),
        "replace_captions" => replace_captions(call),
        "video_look" => with_video(call, |video, templates| json!(Look::of_video(video, templates).map(Look::id))),
        "template_look" => with_template(call, |t, templates| json!(Look::of_template(t, templates).map(Look::id))),
        "spoken" => spoken(call),
        "key_words_on_page" => key_words_on_page(call),
        "key_words" => key_words(call),
        "draw_look" => draw_look(call),
        "look_text_changes" => text_changes(call),
        _ => return None,
    })
}

fn with_page(call: &Call, work: impl FnOnce(String) -> String) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        page: String,
    }
    reply(work(call.read::<Input>()?.page))
}

fn with_video(call: &Call, work: impl FnOnce(&Video, &[takeworks_library::Template]) -> Value) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        video: Video,
    }
    Ok(work(&call.read::<Input>()?.video, &call.library.templates()?))
}

fn with_template(call: &Call, work: impl FnOnce(&ChosenTemplate, &[takeworks_library::Template]) -> Value) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        template: ChosenTemplate,
    }
    Ok(work(&call.read::<Input>()?.template, &call.library.templates()?))
}

fn attach_edits(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        page: String,
        edits: Option<Vec<Value>>,
        always: bool,
    }
    let Input { page, edits, always } = call.read()?;
    reply(edits::attach(&page, &edits.unwrap_or_default(), always))
}

fn check_edits(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        edits: Value,
        pictures: Vec<String>,
    }
    let Input { edits, pictures } = call.read()?;
    reply(edits::check(&edits, &pictures)?)
}

fn describe_edits(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        edits: Option<Vec<Edit>>,
    }
    reply(edits::describe(&call.read::<Input>()?.edits.unwrap_or_default()))
}

/// Text, first second, last second, time of each word.
type CaptionRow = (String, f64, f64, Vec<f64>);

fn split(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        sentence: Sentence,
        max: usize,
    }
    let Input { sentence, max } = call.read()?;
    let rows = captions::split(&sentence, max).into_iter().map(|c| (c.text, c.start, c.end, c.words));
    reply(rows.collect::<Vec<CaptionRow>>())
}

fn elements(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        style: Option<String>,
        captions: Vec<CaptionRow>,
        duration: f64,
        box_height: i64,
    }
    let Input { style, captions, duration, box_height } = call.read()?;
    let markup = match style.as_deref().and_then(CaptionStyle::from_id) {
        Some(style) => Markup::Styled { style, box_height },
        None => Markup::Plain,
    };
    let captions: Vec<Caption> =
        captions.into_iter().map(|(text, start, end, words)| Caption { text, start, end, words }).collect();
    reply(captions::elements(&captions, markup, duration))
}

fn caption_css(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        style: Option<String>,
        size: f64,
        is_wide: bool,
        width: f64,
        fonts_to: PathBuf,
    }
    let Input { style, size, is_wide, width, fonts_to } = call.read()?;
    let Some(style) = style.as_deref().and_then(CaptionStyle::from_id) else { return reply("") };
    copy_fonts(style.fonts(), call.assets, &fonts_to)?;
    reply(style.css(size, is_wide, width))
}

fn attach_captions(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        page: String,
        style: Option<String>,
        css: String,
    }
    let Input { page, style, css } = call.read()?;
    reply(captions::attach_style(&page, style.as_deref().and_then(CaptionStyle::from_id), &css))
}

/// `null` when the page has no place for captions.
fn replace_captions(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        page: String,
        new: String,
    }
    let Input { page, new } = call.read()?;
    reply(captions::replace(&page, &new))
}

fn spoken(call: &Call) -> Reply {
    #[derive(Deserialize)]
    struct Input {
        video: Video,
    }
    let words = looks::spoken(&call.read::<Input>()?.video);
    reply(words.into_iter().map(|word| (word.text, word.start, word.end)).collect::<Vec<_>>())
}

#[derive(Deserialize)]
struct LookInput {
    video: Video,
    page: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    look: String,
    #[serde(default)]
    line_length: usize,
}

impl LookInput {
    fn narration(&self) -> CutNarration {
        self.video.narration.clone().unwrap_or_default()
    }

    fn page(&self) -> &str {
        self.page.as_deref().unwrap_or_default()
    }
}

fn key_words_on_page(call: &Call) -> Reply {
    let input: LookInput = call.read()?;
    reply(looks::key_words_on_page(&input.video, input.page(), &input.title))
}

fn key_words(call: &Call) -> Reply {
    let input: LookInput = call.read()?;
    reply(looks::key_words(&input.video, &input.narration(), input.page()))
}

/// The page, and the key words to keep with the video.
fn draw_look(call: &Call) -> Reply {
    let input: LookInput = call.read()?;
    let narration = input.narration();
    let look = Look::from_id(&input.look).ok_or("no such look")?;
    copy_fonts(look.fonts(), call.assets, &call.videos.web(&input.video.id).join(PAGE_ASSETS))?;
    let key_words = looks::key_words(&input.video, &narration, "");
    let page = looks::draw(look, &input.video, &narration, &key_words, input.page(), input.line_length);
    Ok(json!({"page": page, "key_words": key_words}))
}

/// Text changed on the page, and the key words to keep with the video.
fn text_changes(call: &Call) -> Reply {
    let input: LookInput = call.read()?;
    let narration = input.narration();
    let key_words = looks::key_words(&input.video, &narration, "");
    let changes = looks::text_changes(&input.video, &narration, &key_words, input.page.as_deref());
    Ok(json!({"changes": changes, "key_words": key_words}))
}
