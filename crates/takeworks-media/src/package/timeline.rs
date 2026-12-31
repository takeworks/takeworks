//! The timeline that Premiere and DaVinci Resolve open, in the format of Final Cut Pro 7.

use std::path::Path;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::xml::Element;
use crate::Size;

/// Frames in a second.
const RATE: u32 = 30;

/// A picture or a sound file on the timeline.
#[derive(Debug)]
pub(super) struct Part {
    /// Shown in the editor.
    pub name: String,
    /// From the folder of the package, with `/`.
    pub file: String,
}

/// The whole timeline.
#[derive(Debug)]
pub(super) struct Timeline<'a> {
    /// Title of the video.
    pub name: &'a str,
    /// Length in frames.
    pub length: u64,
    /// Size of the pictures.
    pub size: Size,
    /// Scenes one after another, each with its first frame and the frame after its last.
    pub scenes: &'a [(Part, u64, u64)],
    /// Sounds from start to end, each with its channels.
    pub sounds: &'a [(Part, usize)],
}

fn rate() -> Element {
    Element::new("rate").child(Element::text("timebase", RATE)).child(Element::text("ntsc", "FALSE"))
}

/// A piece of a file on a track, from its start.
fn clip_item(id: String, name: &str, length: u64, start: u64, end: u64) -> Element {
    Element::new("clipitem").with("id", id).children([
        Element::text("name", name),
        Element::text("enabled", "TRUE"),
        Element::text("duration", length),
        rate(),
        Element::text("start", start),
        Element::text("end", end),
        Element::text("in", 0),
        Element::text("out", end - start),
    ])
}

/// The address of a file, the way Final Cut Pro writes it. Editors do not take relative ones.
fn address(folder: &Path, file: &str) -> String {
    const LEFT_ALONE: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'_').remove(b'.').remove(b'-').remove(b'~');
    let path = folder.to_string_lossy();
    // Windows: \\?\C:\Videos
    let path = path.strip_prefix(r"\\?\").unwrap_or(&path).replace('\\', "/");
    let path = path.trim_start_matches('/');
    let (drive, path) = match path.split_once(':') {
        Some((drive, rest)) if cfg!(windows) => (format!("{drive}:"), rest),
        _ => (String::new(), path),
    };
    format!("file://localhost/{drive}{}", utf8_percent_encode(&format!("{path}/{file}"), LEFT_ALONE))
}

impl Timeline<'_> {
    /// The text of the file. `folder`: where the package will be.
    pub fn write(&self, folder: &Path) -> String {
        let file = |id: String, part: &Part, length: u64, media: Element| {
            let name = part.file.rsplit('/').next().unwrap_or_default();
            Element::new("file").with("id", id).children([
                Element::text("name", name),
                Element::text("pathurl", address(folder, &part.file)),
                rate(),
                Element::text("duration", length),
                Element::new("media").child(media),
            ])
        };
        let size = || [Element::text("width", self.size.width), Element::text("height", self.size.height)];
        let square = || [Element::text("pixelaspectratio", "square"), Element::text("fielddominance", "none")];

        let scenes = self.scenes.iter().zip(1..).map(|((part, start, end), i)| {
            let about = Element::new("samplecharacteristics")
                .child(rate())
                .children(size())
                .child(Element::text("anamorphic", "FALSE"))
                .children(square());
            let length = end - start;
            clip_item(format!("picture-{i}"), &part.name, length, *start, *end).child(file(
                format!("picture-file-{i}"),
                part,
                length,
                Element::new("video").child(about),
            ))
        });
        let about = Element::new("samplecharacteristics").child(rate()).children(size()).children(square());
        let video = Element::new("video")
            .child(Element::new("format").child(about))
            .child(Element::new("track").children(scenes));

        let mut audio = Element::new("audio").child(Element::text("numOutputChannels", 2));
        let mut tracks = 0;
        for ((part, channels), i) in self.sounds.iter().zip(1..) {
            for channel in 1..=*channels {
                let id = format!("sound-file-{i}");
                // the file is described once, the other channel only names it
                let source = if channel > 1 {
                    Element::new("file").with("id", id)
                } else {
                    let about = Element::new("samplecharacteristics")
                        .child(Element::text("depth", 16))
                        .child(Element::text("samplerate", 48000));
                    let media = Element::new("audio").child(about).child(Element::text("channelcount", channels));
                    file(id, part, self.length, media)
                };
                let from = Element::new("sourcetrack")
                    .child(Element::text("mediatype", "audio"))
                    .child(Element::text("trackindex", channel));
                // left and right move together
                let linked = (1..=*channels).filter(|_| *channels > 1).map(|other| {
                    Element::new("link").children([
                        Element::text("linkclipref", format!("sound-{i}-{other}")),
                        Element::text("mediatype", "audio"),
                        Element::text("trackindex", tracks + other),
                        Element::text("clipindex", 1),
                    ])
                });
                let item = clip_item(format!("sound-{i}-{channel}"), &part.name, self.length, 0, self.length);
                audio = audio.child(Element::new("track").child(item.child(source).child(from).children(linked)));
            }
            tracks += channels;
        }

        let sequence = Element::new("sequence").with("id", "shortskit").children([
            Element::text("name", self.name),
            Element::text("duration", self.length),
            rate(),
            Element::new("media").child(video).child(audio),
        ]);
        let mut text = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n".to_owned();
        Element::new("xmeml").with("version", 4).child(sequence).write(&mut text, 0);
        text
    }
}
