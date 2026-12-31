//! Runs other programs, and stops them together with everything they started.

use std::{ffi::OsStr, path::Path, process::Stdio, time::Duration};

use takeworks_programs::{Group, last_words};
use tokio::{process::Command, time::timeout};

use crate::{Error, Result};

/// What a program left behind.
#[derive(Debug)]
pub(crate) struct Finished {
    pub succeeded: bool,
    pub output: Vec<u8>,
    pub errors: String,
}

/// Runs a program without a shell, for at most `patience`. Dropping the future stops it.
pub(crate) async fn run(
    program: impl AsRef<OsStr>,
    arguments: impl IntoIterator<Item: AsRef<OsStr>>,
    patience: Duration,
) -> Result<Finished> {
    let mut command = Command::from(takeworks_programs::command(program));
    command.args(arguments).current_dir(std::env::temp_dir());
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let child = command.spawn()?;
    let group = Group::new(child.id());
    let done =
        timeout(patience, child.wait_with_output()).await.map_err(|_| Error::internal("a program took too long"))??;
    group.ended();
    Ok(Finished {
        succeeded: done.status.success(),
        output: done.stdout,
        errors: String::from_utf8_lossy(&done.stderr).into_owned(),
    })
}

/// Runs `ffmpeg`. Its last words are the error when it fails.
pub(crate) async fn ffmpeg(arguments: impl IntoIterator<Item: AsRef<OsStr>>, patience: Duration) -> Result<()> {
    let quiet = ["-v", "error", "-y"].map(|word| OsStr::new(word).to_owned());
    let all = quiet.into_iter().chain(arguments.into_iter().map(|word| word.as_ref().to_owned()));
    let done = run("ffmpeg", all, patience).await?;
    if done.succeeded { Ok(()) } else { Err(Error::internal(format!("ffmpeg: {}", last_words(&done.errors)))) }
}

/// The second at which `ffmpeg` counts a media file as started, which is not always zero. `-ss` counts
/// from there. Versions disagree about files made of fragments: see [`first_packet`] for the truth.
pub(crate) async fn start_time(file: &Path) -> Result<Option<f64>> {
    ask_for_time(file, &["-show_entries", "format=start_time"]).await
}

/// The second written on the first picture or piece of sound in a file.
pub(crate) async fn first_packet(file: &Path) -> Result<Option<f64>> {
    ask_for_time(file, &["-read_intervals", "%+#1", "-show_entries", "packet=pts_time"]).await
}

async fn ask_for_time(file: &Path, question: &[&str]) -> Result<Option<f64>> {
    let ask = ["-v", "error", "-of", "csv=p=0"].iter().chain(question).map(OsStr::new);
    let done = run("ffprobe", ask.chain([file.as_os_str()]), Duration::from_secs(30)).await?;
    let printed = String::from_utf8_lossy(&done.output);
    let first = printed.lines().next().unwrap_or_default().trim_matches([',', ' ', '\r']);
    Ok(first.parse().ok().filter(|_| done.succeeded))
}

#[cfg(test)]
pub(crate) mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[cfg(unix)]
    use super::*;

    /// A small web server for tests. `answer` turns a path into a status, a content type or a whole
    /// header line, and a body. It understands byte ranges. Returns its address with a slash.
    pub(crate) async fn serve(
        answer: impl Fn(&str) -> (u16, &'static str, Vec<u8>) + Send + Sync + Copy + 'static,
    ) -> String {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        let Ok(byte) = stream.read_u8().await else { return };
                        request.push(byte);
                    }
                    let request = String::from_utf8_lossy(&request).to_lowercase();
                    let path = request.split(' ').nth(1).unwrap_or("/");
                    let (mut status, kind, mut body) = answer(path);
                    let range = request.lines().find_map(|line| line.strip_prefix("range: bytes=")?.split_once('-'));
                    if let (200, Some((from, to))) = (status, range) {
                        let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
                        body = body[from.min(body.len())..(to + 1).min(body.len())].to_vec();
                        status = 206;
                    }
                    let kind = if kind.contains(": ") { kind.to_owned() } else { format!("content-type: {kind}") };
                    let head = format!(
                        "HTTP/1.1 {status} x\r\n{kind}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    if !request.starts_with("head") {
                        let _ = stream.write_all(&body).await;
                    }
                    let _ = stream.shutdown().await;
                });
            }
        });
        format!("http://127.0.0.1:{port}/")
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stopping_reaches_what_the_program_started() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("id");
        let script = format!("sleep 30 & echo $! > '{}'; wait", file.display());
        let short = run("sh", ["-c", script.as_str()], Duration::from_millis(500)).await;
        assert!(short.is_err());
        let id: i32 = std::fs::read_to_string(file).unwrap().trim().parse().unwrap();
        let id = rustix::process::Pid::from_raw(id).unwrap();
        for _ in 0..50 {
            if rustix::process::test_kill_process(id).is_err() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("the sleeping child is still there");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn returns_what_was_printed() {
        let done = run("sh", ["-c", "echo out; echo err >&2; exit 3"], Duration::from_secs(5)).await.unwrap();
        assert_eq!((done.succeeded, done.output.as_slice(), done.errors.as_str()), (false, &b"out\n"[..], "err\n"));
    }
}
