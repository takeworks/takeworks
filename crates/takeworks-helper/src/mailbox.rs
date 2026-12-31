//! Leaves a request in the folder and waits for the answer. The app looks for these files.

use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

use crate::{Error, request::Request};

/// The app is running one of its tools.
const BUSY: &str = ".tw-busy";
const PAUSE: Duration = Duration::from_millis(200);

/// Two files, and how long to wait for the second.
struct Mailbox {
    request: &'static str,
    answer: &'static str,
    patience: Duration,
}

impl Mailbox {
    fn of(request: &Request) -> Self {
        let (request, answer, seconds) = match request {
            Request::Photo(_) => (".photo-in", ".photo-out", 240),
            Request::Call(..) => (".call-in", ".call-out", 240),
            // agents end a command that takes much longer, so they are told to come back
            Request::Run(..) | Request::Wait => (".tw-in", ".tw-out", 80),
        };
        Self { request, answer, patience: Duration::from_secs(seconds) }
    }
}

fn remove(file: &Path) -> io::Result<()> {
    fs::remove_file(file).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
}

pub(crate) fn ask(folder: &Path, request: &Request) -> Result<String, Error> {
    ask_within(folder, request, Mailbox::of(request))
}

fn ask_within(folder: &Path, request: &Request, mailbox: Mailbox) -> Result<String, Error> {
    let answer = folder.join(mailbox.answer);
    let is_tool = matches!(request, Request::Run(..) | Request::Wait);
    if let Some(text) = request.text() {
        if is_tool && folder.join(BUSY).exists() {
            return Err(Error::Busy);
        }
        remove(&answer)?;
        // the app must never see half a request
        let unfinished = folder.join(".tw-new");
        fs::write(&unfinished, text)?;
        fs::rename(unfinished, folder.join(mailbox.request))?;
    }
    let start = Instant::now();
    loop {
        match fs::read(&answer) {
            Ok(text) => return Ok(String::from_utf8_lossy(&text).into_owned()),
            // Windows refuses to open a file that is just being put in its place
            Err(_) if start.elapsed() < mailbox.patience => std::thread::sleep(PAUSE),
            Err(_) => return Err(if is_tool { Error::StillRunning } else { Error::NoAnswer }),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn quick(request: &Request) -> Mailbox {
        Mailbox { patience: Duration::from_millis(300), ..Mailbox::of(request) }
    }

    #[test]
    fn the_answer_of_the_app_comes_back() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        fs::write(folder.join(".photo-out"), "an old answer").unwrap();
        std::thread::scope(|threads| {
            let app = threads.spawn(|| {
                let request = folder.join(".photo-in");
                while !request.exists() {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert_eq!(fs::read_to_string(&request).unwrap(), "1,2");
                fs::write(folder.join(".photo-out"), "Took 2 pictures").unwrap();
            });
            assert_eq!(ask(folder, &Request::Photo("1,2".into())).unwrap(), "Took 2 pictures");
            app.join().unwrap();
        });
    }

    #[test]
    fn a_long_tool_is_waited_for_again() {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let run = Request::Run("cut".into(), json!({}));
        assert!(matches!(ask_within(folder, &run, quick(&run)), Err(Error::StillRunning)));
        assert_eq!(fs::read_to_string(folder.join(".tw-in")).unwrap(), r#"["cut",{}]"#);
        fs::write(folder.join(BUSY), "").unwrap();
        assert!(matches!(ask(folder, &run), Err(Error::Busy)));
        fs::write(folder.join(".tw-out"), "done").unwrap();
        assert_eq!(ask(folder, &Request::Wait).unwrap(), "done");
        let photo = Request::Photo("1".into());
        assert!(matches!(ask_within(folder, &photo, quick(&photo)), Err(Error::NoAnswer)));
    }
}
