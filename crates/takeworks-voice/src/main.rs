//! Reads texts aloud: `takeworks-voice <english|vietnamese> <model folder> <language folder> <list>`.
//!
//! The list is a JSON file with `[text, voice, file to write]` for each recording. Each finished file is told on a line of its own.

use std::{path::Path, process::ExitCode};

use takeworks_voice::{English, Result, Sound, Vietnamese};

/// Reads a text with a voice.
type Read = dyn FnMut(&str, &str) -> Result<Sound>;

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [engine, models, language, list] = arguments.as_slice() else {
        eprintln!("takeworks-voice <english|vietnamese> <model folder> <language folder> <list of recordings>");
        return ExitCode::from(2);
    };
    let work = || {
        let list = std::fs::read(list).map_err(|e| e.to_string())?;
        let list: Vec<(String, String, String)> = serde_json::from_slice(&list).map_err(|e| e.to_string())?;
        read(&engine.to_string_lossy(), Path::new(models), Path::new(language), &list).map_err(|e| e.to_string())
    };
    // the first thread of a Windows program has a small stack, too small for the models
    let done = std::thread::scope(|scope| {
        let worker =
            std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, work).map_err(|e| e.to_string())?;
        worker.join().unwrap_or_else(|_| Err("the voice stopped unexpectedly".to_owned()))
    });
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn read(engine: &str, models: &Path, language: &Path, list: &[(String, String, String)]) -> Result<()> {
    let mut voice: Box<Read> = match engine {
        "english" => {
            let mut voice = English::open(models, language)?;
            Box::new(move |text, name| voice.read(text, name))
        }
        "vietnamese" => {
            let mut voice = Vietnamese::open(models, language)?;
            Box::new(move |text, name| voice.read(text, name))
        }
        other => return Err(takeworks_voice::Error::NoSuchVoice(other.to_owned())),
    };
    for (text, name, file) in list {
        voice(text, name)?.save(Path::new(file))?;
        println!("{file}");
    }
    Ok(())
}
