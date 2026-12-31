//! Prints what is said in sound files with 16000 samples a second: `cargo run --example listen -- <folder with models> <language or auto> <file.wav>...`

use std::{path::PathBuf, time::Instant};

use takeworks_speech::{Recognizer, Stop};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut words = std::env::args().skip(1);
    let (Some(folder), Some(language)) = (words.next(), words.next()) else {
        return Err("a folder and a language".into());
    };
    let recognizer = Recognizer::new([PathBuf::from(folder)]);
    for sound in words.map(PathBuf::from) {
        let begun = Instant::now();
        let heard = recognizer.listen(&sound, &language, &Stop::default())?;
        let seconds = begun.elapsed().as_secs_f64();
        let text: Vec<&str> = heard.words.iter().map(|word| word.text.as_str()).collect();
        let spoken = heard.language.unwrap_or_default();
        println!("{}\t{spoken}\t{seconds:.2}\t{}", sound.display(), text.join(" "));
        if !spoken.is_empty() {
            println!("again\t{}", recognizer.second_opinion(&sound, &spoken, &Stop::default())?);
        }
    }
    Ok(())
}
