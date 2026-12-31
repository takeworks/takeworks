//! Draws three pictures that show what a video made with a template looks like.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use regex::Regex;
use takeworks_library::Template;
use takeworks_programs::Stop;
use takeworks_video::Frame;

use super::{Say, language};
use crate::{Ask, Camera, Desk, Error, Result, Spent, work::busy};

const SCENES: u32 = 3;
const TRIES: usize = 2;
/// Below this, the brightness of a picture varies so little that it is empty.
const EMPTY: f64 = 6.0;

/// Small stories without words. The template decides which one, so that drawing again shows the same.
const STORIES: [&str; 4] = [
    "a cat pushes a cup off a table",
    "someone waters a tiny plant and it becomes a tree",
    "a paper plane flies out of an office window over a city",
    "a kid and a grandparent fix an old radio together",
];

/// The fonts, and a still page: nothing moves in a demo.
const STYLE: &str = "<style>@font-face{font-family:BVN;font-weight:800;src:url(kit/BeVietnamPro-ExtraBold.ttf)}@font-face{font-family:BVN;font-weight:500;src:url(kit/BeVietnamPro-Medium.ttf)}html,body{margin:0}</style>";
const TIMELINE: &str = "<script>window.__timelines={stage:{pause(){return this},time(){return this}}}</script>";

pub(super) async fn draw(desk: &Desk, slug: &str, folder: &Path, say: Say) -> Result<()> {
    let template = desk.library.template(slug)?.ok_or(Error::NotYourTemplate)?;
    say("Drawing three scenes");
    let frame = frame(&template);
    let mut prompt = prompt(&template, frame, language(desk));
    if let Some(page) = desk.library.saved_page(slug) {
        fs::copy(page, folder.join("style.html"))?;
        prompt += "\n\nstyle.html in this folder is a finished video in this exact style. Read it first and draw people, objects and shading the same way.";
    }
    let ask = Ask {
        effort: "medium",
        folder: Some(folder.to_owned()),
        may_edit: true,
        patience: Duration::from_secs(900),
        ..Ask::default()
    };
    let spent = Spent::default();
    for _ in 0..TRIES {
        desk.crew.ask(&ask, &prompt, &spent).await?;
        let page = fs::read(folder.join("demo.html")).unwrap_or_default();
        let page = String::from_utf8_lossy(&page).into_owned();
        if count_scenes(&page) != SCENES as usize {
            prompt += "\n\nThe last try did not leave a demo.html with exactly three clip sections. Write it now.";
            continue;
        }
        say("Capturing the demo frames");
        let (camera, folder) = (desk.camera.clone(), folder.to_owned());
        let pictures = busy(move |stop| photograph(&camera, &page, frame, &folder, stop)).await?;
        if pictures.len() == SCENES as usize {
            let (library, slug) = (desk.library.clone(), slug.to_owned());
            return busy(move |_| Ok(library.set_demo_pictures(&slug, &pictures)?)).await;
        }
        prompt += "\n\nThe page could not be captured, or a frame came out empty. Rewrite demo.html more simply, with fewer shadow filters.";
    }
    Err(Error::NoDemo)
}

fn count_scenes(page: &str) -> usize {
    static SCENE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"class="[^"]*\bclip\b"#).unwrap());
    SCENE.find_iter(page).count()
}

/// The shape of the video it was learned from, or upright.
fn frame(template: &Template) -> Frame {
    let size = template.details.as_ref().and_then(|details| details.references.first()?["aspect"].as_str());
    let size = size.and_then(|size| {
        let (width, height) = size.split_once('x')?;
        Some((width.parse::<f64>().ok()?, height.parse::<f64>().ok()?))
    });
    let code = match size {
        Some((width, height)) if width > height * 1.15 => "16x9",
        Some((width, height)) if width > height * 0.87 => "1x1",
        _ => return Frame::VERTICAL,
    };
    Frame::from_code(code).unwrap_or(Frame::VERTICAL)
}

/// A picture of each scene. Empty ones are left out.
fn photograph(camera: &Camera, page: &str, frame: Frame, folder: &Path, stop: &Stop) -> Result<Vec<PathBuf>> {
    static SCRIPT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<script\b.*?</script\s*>").unwrap());
    if camera.program(stop)?.is_none() {
        return Err(Error::NoCamera);
    }
    // its own folder: the agent wrote in the one above
    let web = folder.join("page");
    fs::create_dir_all(web.join("kit"))?;
    for assets in ["page", "fonts"] {
        let files = fs::read_dir(camera.sources.join(assets))?.flatten();
        for font in files.filter(|file| file.path().extension().is_some_and(|end| end == "ttf")) {
            fs::copy(font.path(), web.join("kit").join(font.file_name()))?;
        }
    }
    let page = SCRIPT.replace_all(page, "");
    let mut pictures = Vec::new();
    for scene in 0..SCENES {
        // each scene on a page of its own: with many shadows, later ones on the same page stay blank
        let start = 2 * scene;
        let only = format!(
            "<style>section.clip:not([data-start='{start}']):not([data-start='{start}.0']){{display:none!important}}</style>"
        );
        fs::write(web.join("index.html"), format!("{STYLE}{page}{TIMELINE}{only}"))?;
        for _ in 0..2 {
            let shots = folder.join(format!("shots-{scene}"));
            match fs::remove_dir_all(&shots) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
            let taken = camera.picture(&web, frame, (2 * SCENES, start + 1), &shots, stop);
            stop.check()?;
            if let Some(picture) = taken.ok().filter(|picture| shows_something(picture)) {
                pictures.push(picture);
                break;
            }
        }
    }
    Ok(pictures)
}

fn shows_something(picture: &Path) -> bool {
    let Ok(picture) = image::open(picture) else { return false };
    let picture = picture.to_rgb8();
    let count = picture.pixels().len().max(1) as f64;
    (0..3).any(|part| {
        let values = || picture.pixels().map(|pixel| f64::from(pixel[part]));
        let average = values().sum::<f64>() / count;
        (values().map(|value| (value - average).powi(2)).sum::<f64>() / count).sqrt() > EMPTY
    })
}

fn prompt(template: &Template, frame: Frame, language: &str) -> String {
    let look = if template.look.is_empty() {
        let story: String = template.story.chars().take(1200).collect();
        format!(
            "Clean flat illustration, warm colours, thick shapes, soft shadows. It must fit this way of telling: {story}"
        )
    } else {
        template.look.clone()
    };
    let colors = if template.palette.is_empty() {
        String::new()
    } else {
        format!("Main colours: {}\n", template.palette.join(", "))
    };
    let story = STORIES[template.slug.chars().map(|c| c as usize).sum::<usize>() % STORIES.len()];
    let (width, height) = (frame.width, frame.height);
    let is_tall = height > width;
    let (left, right) = if is_tall { (70, 920) } else { (120, width - 120) };
    let lowest = if is_tall { 1500 } else { height - 90 };
    format!(
        r#"Draw three still demo frames that show what a video made with this template looks like. Write them to one file, demo.html, in this folder. Do not touch any other file.

THE LOOK, follow it closely:
{look}
{colors}
THE SCENES: a small story anyone gets at a glance: {story}. Frame 1 is the opening, frame 2 a close or detailed moment, frame 3 the most striking moment. Three clearly different compositions, same people, objects and colours throughout.

File
- A page of {width}x{height} px. Exactly three <section class="clip"> elements, each position:absolute, left 0, top 0, {width}x{height} px, overflow hidden, with data-start="0", "2", "4", data-duration="2" and a short data-label.
- Everything is drawn inline with SVG, HTML and CSS. No scripts, no external files, no network, no animation. The font BVN (weight 800) and BVN 500 are already available as font-family BVN.
- Fill the frame to every edge with real foreground, subject and background. Large subject. Nothing cut off by accident, no overlapping text.
- On each frame one short caption of 2 to 5 words in {language}, styled exactly as the look says, inside x {left} to {right}, no lower than y={lowest}. No other text, no numbers, no logo.
- If the look is built on filmed people, draw a simple illustrated person in the same framing. Never imitate a real person, brand or existing character.

When the file is written, answer with one short sentence."#
    )
}
