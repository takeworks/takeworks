//! Serves one folder on this computer only, so the pages have a real address and report full error messages.

use std::{
    io::SeekFrom,
    ops::Range,
    path::{Component, Path, PathBuf},
};

use tokio::{
    io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

/// The most of a video in one answer. A browser opens only six connections to one address, and a paused player keeps
/// one busy until its answer is read to the end: with long ones, four pages of two clips each wait forever.
const PIECE: u64 = 1 << 20;

/// Starts serving and returns `127.0.0.1:port`. It stops when the program ends.
pub async fn serve(folder: PathBuf) -> std::io::Result<String> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?.to_string();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let folder = folder.clone();
            tokio::spawn(async move {
                let _ = answer(socket, &folder).await;
            });
        }
    });
    Ok(address)
}

async fn answer(mut socket: TcpStream, folder: &Path) -> std::io::Result<()> {
    let mut request = Vec::new();
    let mut part = [0; 4096];
    while !request.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut part).await?;
        if n == 0 || request.len() > 64 << 10 {
            return Ok(());
        }
        request.extend_from_slice(&part[..n]);
    }
    let line = String::from_utf8_lossy(&request);
    let path = line.split(' ').nth(1).unwrap_or("/");
    let body = match find(folder, path) {
        Some(file) => read(&file, &line).await.ok().map(|(b, part)| (kind(&file), b, part)),
        None => None,
    };
    let (status, kind, body, part) = match body {
        Some((kind, body, Some(part))) => ("206 Partial Content", kind, body, part),
        Some((kind, body, None)) => ("200 OK", kind, body, String::new()),
        None => ("404 Not Found", "text/plain", Vec::new(), String::new()),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\n{part}Connection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(&body).await?;
    socket.shutdown().await
}

/// The file, or only the part of it that was asked for, with the header that says which. Without parts, the browser
/// cannot move to a moment of a video and always shows its first frame.
async fn read(file: &Path, request: &str) -> std::io::Result<(Vec<u8>, Option<String>)> {
    let mut opened = tokio::fs::File::open(file).await?;
    let all = opened.metadata().await?.len();
    let mut body = Vec::new();
    let Some(part) = part(request, all) else {
        opened.read_to_end(&mut body).await?;
        return Ok((body, None));
    };
    opened.seek(SeekFrom::Start(part.start)).await?;
    opened.take(part.end - part.start).read_to_end(&mut body).await?;
    Ok((body, Some(format!("Content-Range: bytes {}-{}/{all}\r\n", part.start, part.end - 1))))
}

/// The bytes a request asks for, no more than a piece; the browser asks for the next. `None`: all of them.
fn part(request: &str, all: u64) -> Option<Range<u64>> {
    let header = request.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("range").then(|| value.trim())
    })?;
    let (start, last) = header.strip_prefix("bytes=")?.split_once('-')?;
    let mut part = if start.is_empty() {
        all.saturating_sub(last.parse().ok()?)..all
    } else {
        let last = if last.is_empty() { all } else { last.parse::<u64>().ok()?.saturating_add(1) };
        start.parse().ok()?..all.min(last)
    };
    part.end = part.end.min(part.start.saturating_add(PIECE));
    (part.start < part.end).then_some(part)
}

/// The file behind an address, never outside the folder.
fn find(folder: &Path, address: &str) -> Option<PathBuf> {
    let path = address.split(['?', '#']).next()?.trim_start_matches('/');
    let mut bytes = Vec::new();
    let mut rest = path.as_bytes();
    while let [first, tail @ ..] = rest {
        if *first == b'%' && tail.len() >= 2 {
            bytes.push(u8::from_str_radix(std::str::from_utf8(&tail[..2]).ok()?, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(*first);
            rest = tail;
        }
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir)).then(|| folder.join(path))
}

fn kind(file: &Path) -> &'static str {
    match file.extension().and_then(|x| x.to_str()).unwrap_or_default().to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "avif" => "image/avif",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_can_be_read_from_the_middle() {
        let asked = |range: &str| part(&format!("GET /a.mp4 HTTP/1.1\r\nrange: {range}\r\n\r\n"), 100);
        assert_eq!(asked("bytes=0-"), Some(0..100));
        assert_eq!(asked("bytes=40-49"), Some(40..50));
        assert_eq!(asked("bytes=40-900"), Some(40..100));
        assert_eq!(asked("bytes=-10"), Some(90..100));
        assert_eq!((asked("bytes=100-"), asked("bytes=1-2,5-6"), asked("lines=1-2")), (None, None, None));
        assert_eq!(part("Range: bytes=5-", 9 * PIECE), Some(5..PIECE + 5));
        assert_eq!(part("GET /a.mp4 HTTP/1.1\r\n\r\n", 100), None);
    }

    #[test]
    fn addresses_stay_inside_the_folder() {
        let folder = Path::new("web");
        assert_eq!(find(folder, "/pictures/a%20b.jpg?v=2"), Some(folder.join("pictures/a b.jpg")));
        assert_eq!(find(folder, "/../secret"), None);
        assert_eq!(find(folder, "/a/%2e%2e/%2e%2e/secret"), None);
        assert_eq!(find(folder, "//etc/passwd"), Some(folder.join("etc/passwd")));
    }
}
