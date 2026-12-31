//! Makes vertical videos from a long one:
//! `cargo run --release -p takeworks-pipeline --example long_video -- <video> <folder> [how many] [#style ...] [--part 1]`
//!
//! Styles: #cards #color-pop #backdrop #desk-note #marker. It asks the agent in `SK_AGENT`, else Claude.

use std::{path::PathBuf, sync::Arc};

use takeworks_clips::Style;
use takeworks_pipeline::{Camera, Crew, LongVideo, Wish};
use takeworks_speech::Recognizer;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut words = std::env::args().skip(1);
    let (Some(source), Some(folder)) = (words.next(), words.next()) else {
        return Err("give a video and a folder for the results".into());
    };
    let mut wish =
        Wish { source: source.into(), folder: folder.into(), count: 3, styles: Vec::new(), only: Vec::new() };
    while let Some(word) = words.next() {
        if let Some(name) = word.strip_prefix('#') {
            wish.styles.push(Style::named(name).ok_or_else(|| format!("there is no style #{name}"))?);
        } else if word == "--part" {
            wish.only.push(words.next().ok_or("--part needs a number")?.parse()?);
        } else {
            wish.count = word.parse()?;
        }
    }
    if wish.styles.is_empty() {
        wish.styles.push(Style::Cards);
    }

    // settings of its own, so that it never changes those of the app
    let home = tempfile::tempdir()?;
    let search_path = std::env::var("PATH")?;
    let agents = takeworks_agent::Agents::new(search_path.clone(), home.path().join("models.json"), Default::default());
    let crew = Crew {
        settings: Arc::new(takeworks_settings::SettingsFile::new(home.path().join("settings.json"))),
        agents: Arc::new(agents),
        search_path,
        helper: PathBuf::new(),
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let models = std::env::var_os("TAKEWORKS_MODELS").map(PathBuf::from).unwrap_or_else(|| root.join("models"));
    let maker = LongVideo {
        crew: &crew,
        recognizer: &Recognizer::new([models]),
        camera: &Camera { tools: root.join("tools"), sources: root.join("assets") },
        fonts: &root.join("assets/page"),
    };
    for made in maker.make(wish, |step| println!("{step}")).await? {
        println!("{} ({:.1} s): {}. {}", made.file.display(), made.duration, made.title, made.reason);
    }
    Ok(())
}
