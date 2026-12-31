//! `tw`: the one program an agent may start while it makes a video.
//!
//! Agents run in a sandbox and cannot take photos of their page or use the app's tools. This program
//! leaves a request in the current folder, which is the folder of the video's page. The app sees it,
//! does the work outside the sandbox and leaves the answer next to it. No network and no keys here.

use std::process::ExitCode;

mod mailbox;
mod request;

use request::Request;

const HELP: &str = "\
photo <second,second,...>        photos of the page at these moments
run <tool> '<json>'              one of the app's tools
wait                             goes on waiting for that tool
call <server> <tool> '<json>'    a tool the person plugged in
Instead of '<json>' you can give the name of a file that ends in .json, such as args.json.";

/// Why there is no answer. The agent reads these.
#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("{HELP}")]
    Usage,
    #[error(
        "Bad JSON: {0}. For text with quotes, write the JSON to args.json first and give args.json instead of the JSON."
    )]
    Json(String),
    #[error("Another tool is still running. Run: {0} wait", name())]
    Busy,
    #[error("STILL RUNNING. Run: {0} wait", name())]
    StillRunning,
    #[error("The app did not answer, try again later")]
    NoAnswer,
    #[error("This only works in the folder of a video: {0}")]
    Folder(#[from] std::io::Error),
}

/// How the agent started this program.
fn name() -> String {
    std::env::args().next().unwrap_or_else(|| "./tw".into())
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let answer = Request::parse(&arguments, |file| std::fs::read_to_string(file))
        .and_then(|request| mailbox::ask(".".as_ref(), &request));
    match answer {
        Ok(answer) => {
            println!("{answer}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            // some agents only show what is printed the normal way
            println!("{e}");
            ExitCode::FAILURE
        }
    }
}
