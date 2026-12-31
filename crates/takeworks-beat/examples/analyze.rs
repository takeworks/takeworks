//! Prints the beat map of a song as JSON: `cargo run --release --example analyze -- song.mp3 [start] [end]`

use std::{env, error::Error, path::Path};

use takeworks_beat::{Clip, analyze_file};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let path = args.first().ok_or("usage: analyze <song> [start] [end]")?;
    let start = args.get(1).map_or(Ok(0.0), |s| s.parse())?;
    let end = args.get(2).map(|s| s.parse()).transpose()?;
    let map = analyze_file(Path::new(path), Clip { start, end })?;
    println!("{}", serde_json::to_string(&map)?);
    Ok(())
}
