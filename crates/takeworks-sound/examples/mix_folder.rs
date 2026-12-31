//! Builds the voice track and the mix of video folders by hand, or measures songs. A folder with a
//! folder `tracks` in it also gets the separate tracks.
//!
//! `cargo run -p takeworks-sound --example mix_folder -- <sounds> <folder or song>...`

use std::{path::PathBuf, time::Instant};

use takeworks_sound::{Mix, Stop, build_voice, measure, mix, split_mix};

fn main() {
    let mut paths = std::env::args_os().skip(1).map(PathBuf::from);
    let sounds = paths.next().expect("the folder with the sounds");
    for path in paths {
        let start = Instant::now();
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if path.is_file() {
            println!(
                "{name}\t{}",
                measure(&path, &Stop::default()).map_or_else(|e| e.to_string(), |beat| format!("{beat:?}"))
            );
            continue;
        }
        if path.join("build/lines.json").is_file() || path.join("silent").is_file() {
            let voice = build_voice(&path, path.join("silent").is_file());
            println!("{name}: voice {:?}", voice.map(|(seconds, sentences)| (seconds, sentences.len())));
        }
        let build = path.join("build");
        let tracks = path.join("tracks");
        let job = Mix { video: path, sounds: sounds.clone() };
        println!("{name}: {:?} in {:.1} s", mix(&job, &Stop::default()), start.elapsed().as_secs_f32());
        if tracks.is_dir() {
            let written = split_mix(&build, |stem| tracks.join(format!("{stem:?}.wav")), &Stop::default());
            println!("{name}: tracks {written:?}");
        }
    }
}
