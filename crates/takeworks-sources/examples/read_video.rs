//! Tries the real sites by hand: fetches yt-dlp when needed, reads each video and downloads 15 seconds.
//!
//! `cargo run -p takeworks-sources --example read_video -- <folder> <link>...`

use std::{path::PathBuf, time::Instant};

use takeworks_sources::{Steps, YtDlp};

#[tokio::main]
async fn main() {
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(arguments.next().expect("a folder for the program and the downloads"));
    let reader = YtDlp::new(folder.join("yt-dlp"));
    let begin = Instant::now();
    let steps = Steps::new(move |line| eprintln!("  {:5.1} s  {line}", begin.elapsed().as_secs_f32()));
    for (i, link) in arguments.enumerate() {
        let start = Instant::now();
        let video = match reader.youtube(&steps, &link).await {
            Ok(video) => video,
            Err(e) => {
                println!("{link}: {e}");
                continue;
            }
        };
        let read = start.elapsed().as_secs_f32();
        let start = Instant::now();
        let part = folder.join(format!("part-{i}"));
        std::fs::create_dir_all(&part).expect("a folder");
        let from = (video.duration / 2.0).floor();
        let links = (video.picture, video.sound);
        let result = reader.download_part(&steps, &link, links, (from, from + 15.0), &part).await;
        let bytes: u64 = std::fs::read_dir(&part)
            .expect("a folder")
            .flatten()
            .filter_map(|f| f.metadata().ok())
            .map(|m| m.len())
            .sum();
        println!(
            "{link}: read in {read:.1} s, {} s long, {} captions; part {} in {:.1} s, {} KB",
            video.duration,
            video.words.len(),
            result
                .map_or_else(|e| e.to_string(), |at| if at == 0.0 { "directly".into() } else { "the slow way".into() }),
            start.elapsed().as_secs_f32(),
            bytes / 1000
        );
    }
}
