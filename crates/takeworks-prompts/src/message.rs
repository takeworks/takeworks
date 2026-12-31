//! A message from the user as an instruction for an agent.

use takeworks_video::{Message, Note};

use crate::{IMAGE_RULE, Studio, look_text};

/// Which parts of the templates in a message matter for the work at hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplatePart {
    /// The way of telling.
    Story,
    /// The pictures, with captions and layout.
    Look,
}

/// The message with its templates, remarks and pictures spelled out. `frame` is the size of the
/// picture, such as `1080x1920`.
pub fn message_request(studio: &Studio, message: &Message, parts: &[TemplatePart], frame: &str) -> String {
    let mut lines = vec![message.text.clone()];
    for t in &message.templates {
        for part in parts {
            let (kind, text) = match part {
                TemplatePart::Story => ("way of telling", t.story.clone()),
                TemplatePart::Look if t.look.is_empty() => continue,
                TemplatePart::Look => ("visual style", look_text(studio, t)),
            };
            if !text.is_empty() {
                lines.push(format!("Template #{}, {kind}. If the message says where it applies, change only that part, otherwise the whole video: {text}", t.name));
            }
        }
    }
    let about_look = parts.contains(&TemplatePart::Look);
    if about_look {
        let captions = message.templates.iter().filter(|t| !t.captions.is_empty());
        lines.extend(captions.map(|t| format!("Caption style #{}, for every caption: {}", t.name, t.captions)));
        let layouts = message.templates.iter().filter(|t| !t.rules.is_empty());
        lines.extend(layouts.map(|t| format!("Layout rule #{}, for the whole video: {}", t.name, t.rules)));
    }
    lines.extend(message.notes.iter().map(|note| describe(note, frame)));
    if about_look && !message.pictures.is_empty() {
        let pictures = message.pictures.iter();
        lines.extend(pictures.map(|a| {
            format!("- Picture sent with this message: {} ({}x{}, original name {})", a.file, a.w, a.h, a.name)
        }));
        lines.push(IMAGE_RULE.to_owned());
    }
    lines.retain(|line| !line.is_empty());
    lines.join("\n")
}

fn describe(note: &Note, frame: &str) -> String {
    let mut text = format!("- Second {:.1}", note.a);
    if let Some(end) = note.b.filter(|end| *end != 0.0) {
        text += &format!(" to {end:.1}");
    }
    let (x, y) = (note.x.unwrap_or_default(), note.y.unwrap_or_default());
    match (note.w.filter(|w| *w != 0), note.h.filter(|h| *h != 0)) {
        (Some(w), Some(h)) => {
            let (w, h) = (w.div_euclid(2), h.div_euclid(2));
            text += &format!(
                ", the area from x={} to {}, y={} to {} on the {frame} frame, change only what is inside it",
                x - w,
                x + w,
                y - h,
                y + h
            );
        }
        _ if note.x.is_some() => text += &format!(", the point x={x}, y={y} on the {frame} frame"),
        _ => {}
    }
    if let Some(item) = note.item.as_ref().filter(|item| !item.is_empty()) {
        text += &format!(", element {item}");
    }
    let said = if note.text.is_empty() { "what they point at" } else { &note.text };
    format!("{text}: {said}")
}
