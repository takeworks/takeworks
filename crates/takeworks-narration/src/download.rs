//! Fetches files that may be large. A broken download goes on where it stopped.

use std::{
    fs,
    io::{self, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use futures_util::StreamExt;
use reqwest::{Client, StatusCode, header::RANGE, redirect::Policy};
use sha2::{Digest, Sha256};
use takeworks_programs::Stop;

use crate::{
    Error, Result,
    packs::{Download, Gives, part_of, save},
    work::busy,
};

/// How long nothing may arrive.
const PATIENCE: Duration = Duration::from_secs(30);
/// How often it tries again before it gives up.
const TRIES: u32 = 5;

/// A client for the places that keep our files. `is_test` allows servers of this computer.
pub fn client(is_test: bool) -> Result<Client> {
    let client = Client::builder().user_agent("TakeWorks").https_only(!is_test).redirect(Policy::limited(5));
    client.connect_timeout(PATIENCE).read_timeout(PATIENCE).build().map_err(|e| Error::Io(io::Error::other(e)))
}

/// Fetches a file into `home` and counts the bytes in `done`. Only a file with the right checksum is kept.
pub async fn fetch(client: &Client, download: &Download, home: &Path, done: &AtomicU64) -> Result<()> {
    let part = part_of(home, download);
    fs::create_dir_all(part.parent().unwrap_or(home))?;
    let before = done.load(Ordering::Relaxed);
    let mut failures = 0;
    loop {
        let here = fs::metadata(&part).map_or(0, |about| about.len());
        done.store(before + here.min(download.size), Ordering::Relaxed);
        if here >= download.size {
            break;
        }
        match go_on(client, download, &part, here, done, before).await {
            Ok(()) => {}
            Err(e @ (Error::DownloadRefused(..500) | Error::Io(_) | Error::DiskFull)) => return Err(e),
            Err(_) => {}
        }
        let arrived = fs::metadata(&part).map_or(0, |about| about.len()) > here;
        failures = if arrived { 0 } else { failures + 1 };
        if failures >= TRIES {
            return Err(Error::ConnectionLost);
        }
        tokio::time::sleep(Duration::from_secs(2 * u64::from(failures))).await;
    }
    let (download, home) = (download.clone(), home.to_owned());
    busy(move |stop| keep(&download, &part, &home, stop)).await
}

/// One connection, from byte `here` on.
async fn go_on(
    client: &Client,
    download: &Download,
    part: &Path,
    here: u64,
    done: &AtomicU64,
    before: u64,
) -> Result<()> {
    let answer = client.get(&download.url).header(RANGE, format!("bytes={here}-")).send().await;
    let answer = answer.map_err(|_| Error::ConnectionLost)?;
    if !answer.status().is_success() {
        return Err(Error::DownloadRefused(answer.status().as_u16()));
    }
    let goes_on = answer.status() == StatusCode::PARTIAL_CONTENT;
    let mut file = fs::OpenOptions::new().create(true).append(goes_on).write(true).truncate(!goes_on).open(part)?;
    let mut here = if goes_on { here } else { 0 };
    let mut parts = answer.bytes_stream();
    while let Some(bytes) = parts.next().await {
        let bytes = bytes.map_err(|_| Error::ConnectionLost)?;
        file.write_all(&bytes)?;
        here += bytes.len() as u64;
        done.store(before + here.min(download.size), Ordering::Relaxed);
        if here > download.size {
            break; // not our file; the checksum will say so
        }
    }
    Ok(())
}

/// Checks a finished download and puts its files where they belong.
fn keep(download: &Download, part: &Path, home: &Path, stop: &Stop) -> Result<()> {
    if checksum(part, stop)? != download.sha256 {
        fs::remove_file(part)?;
        return Err(Error::DownloadDamaged);
    }
    match &download.gives {
        Gives::File { file } => fs::rename(part, home.join(file))?,
        Gives::Files { holds } => {
            let damaged = |_| Error::DownloadDamaged;
            let mut archive = zip::ZipArchive::new(io::BufReader::new(fs::File::open(part)?)).map_err(damaged)?;
            for held in holds {
                let mut content = Vec::new();
                archive.by_name(&held.inside).map_err(damaged)?.take(held.size + 1).read_to_end(&mut content)?;
                if format!("{:x}", Sha256::digest(&content)) != held.sha256 {
                    return Err(Error::DownloadDamaged);
                }
                save(&home.join(&held.file), &content)?;
            }
            drop(archive);
            fs::remove_file(part)?;
        }
    }
    Ok(())
}

fn checksum(file: &Path, stop: &Stop) -> Result<String> {
    let (mut file, mut sum, mut piece) = (fs::File::open(file)?, Sha256::new(), vec![0; 1 << 20]);
    loop {
        stop.check()?;
        match file.read(&mut piece)? {
            0 => return Ok(format!("{:x}", sum.finalize())),
            read => sum.update(&piece[..read]),
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;
    use crate::packs::Held;

    const CONTENT: &[u8] = b"0123456789";

    /// Answers each connection with the next of these, and tells what was asked.
    async fn server(answers: Vec<String>) -> (String, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/file.bin", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut connection, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 4096];
                let length = connection.read(&mut request).await.unwrap();
                asked.push(String::from_utf8_lossy(&request[..length]).to_lowercase());
                connection.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        (address, served)
    }

    fn answer(status: &str, length: usize, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\ncontent-length: {length}\r\nconnection: close\r\n\r\n{body}")
    }

    fn file(url: String, content: &[u8]) -> Download {
        let sha256 = format!("{:x}", Sha256::digest(content));
        Download { url, size: content.len() as u64, sha256, gives: Gives::File { file: "sub/file.bin".into() } }
    }

    #[tokio::test]
    async fn a_broken_download_goes_on_where_it_stopped() {
        let home = tempfile::tempdir().unwrap();
        let answers = vec![answer("200 OK", 10, "0123"), answer("206 Partial Content", 6, "456789")];
        let (url, served) = server(answers).await;
        let (download, done) = (file(url, CONTENT), AtomicU64::new(100));
        fetch(&client(true).unwrap(), &download, home.path(), &done).await.unwrap();
        assert_eq!(fs::read(home.path().join("sub/file.bin")).unwrap(), CONTENT);
        assert_eq!(done.load(Ordering::Relaxed), 110);
        assert!(download.is_here(home.path()) && !part_of(home.path(), &download).exists());
        let asked = served.await.unwrap();
        assert!(asked[0].contains("range: bytes=0-") && asked[1].contains("range: bytes=4-"));
    }

    #[tokio::test]
    async fn a_wrong_or_refused_file_is_not_kept() {
        let home = tempfile::tempdir().unwrap();
        let (url, _) = server(vec![answer("200 OK", 10, "9876543210"), answer("404 Not Found", 0, "")]).await;
        let (download, client) = (file(url, CONTENT), client(true).unwrap());
        let result = fetch(&client, &download, home.path(), &AtomicU64::new(0)).await;
        assert!(matches!(result, Err(Error::DownloadDamaged)), "{result:?}");
        assert!(!download.is_here(home.path()) && !part_of(home.path(), &download).exists());
        let result = fetch(&client, &download, home.path(), &AtomicU64::new(0)).await;
        assert!(matches!(result, Err(Error::DownloadRefused(404))), "{result:?}");
    }

    #[test]
    fn only_the_named_files_leave_an_archive() {
        let home = tempfile::tempdir().unwrap();
        let part = home.path().join("a.whl.tai");
        let mut archive = zip::ZipWriter::new(fs::File::create(&part).unwrap());
        for name in ["data/words.json", "data/code.py"] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(CONTENT).unwrap();
        }
        archive.finish().unwrap();
        let sum = |content: &[u8]| format!("{:x}", Sha256::digest(content));
        let held = |sha256| Held { inside: "data/words.json".into(), file: "en/words.json".into(), size: 10, sha256 };
        let download = |sha256| Download {
            url: "https://example.com/a.whl".into(),
            size: 1,
            sha256: sum(&fs::read(&part).unwrap()),
            gives: Gives::Files { holds: vec![held(sha256)] },
        };
        let wrong = keep(&download(sum(b"else")), &part, home.path(), &Stop::default());
        assert!(matches!(wrong, Err(Error::DownloadDamaged)));
        keep(&download(sum(CONTENT)), &part, home.path(), &Stop::default()).unwrap();
        assert_eq!(fs::read(home.path().join("en/words.json")).unwrap(), CONTENT);
        assert!(!home.path().join("data").exists() && !part.exists());
    }
}
