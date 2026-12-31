//! Downloads a few seconds out of a long video file.
//!
//! These files start with an index of their fragments, so only the needed bytes are fetched. That is
//! many times faster than downloading as if watching.

use std::{collections::BTreeMap, path::Path, time::Duration};

use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{
    Client, StatusCode,
    header::{HeaderMap, HeaderName, HeaderValue, RANGE},
};
use tokio::io::AsyncWriteExt;

use crate::{Error, Result, youtube::MediaLink};

/// Larger requests get slowed down.
const REQUEST_BYTES: u64 = 4 << 20;
/// The index is always within this many bytes.
const HEAD_BYTES: u64 = 1 << 20;
const AT_ONCE: usize = 4;
const PATIENCE: Duration = Duration::from_secs(40);

/// Some bytes of a file and the seconds they play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fragment {
    pub first: u64,
    pub last: u64,
    pub from: f64,
    pub to: f64,
}

/// Reads numbers off the front of some bytes. `None` at the end.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (found, rest) = self.0.split_first_chunk::<N>()?;
        self.0 = rest;
        Some(*found)
    }

    fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_be_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_be_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_be_bytes)
    }
}

/// The fragments listed at the start of a file, and the size of what comes before the list.
pub(crate) fn index(head: &[u8]) -> Option<(Vec<Fragment>, usize)> {
    let mut start = 0_usize;
    loop {
        let mut reader = Reader(head.get(start..)?);
        let size = reader.u32()?;
        if reader.take()? == *b"sidx" {
            return Some((read_index(&mut reader, start as u64 + u64::from(size))?, start));
        }
        if size < 8 {
            return None;
        }
        start = start.checked_add(usize::try_from(size).ok()?)?;
    }
}

fn read_index(reader: &mut Reader, end: u64) -> Option<Vec<Fragment>> {
    let [version, ..] = reader.take::<4>()?;
    reader.u32()?;
    let ticks = f64::from(reader.u32().filter(|ticks| *ticks > 0)?);
    let (mut time, offset) = if version == 0 {
        (u64::from(reader.u32()?), u64::from(reader.u32()?))
    } else {
        (reader.u64()?, reader.u64()?)
    };
    reader.u16()?;
    let count = reader.u16()?;
    let mut first = end.checked_add(offset)?;
    let mut fragments = Vec::new();
    for _ in 0..count {
        // the top bit says what kind of entry it is
        let size = u64::from(reader.u32()? & 0x7fff_ffff);
        let length = u64::from(reader.u32()?);
        reader.u32()?;
        let next = first.checked_add(size)?;
        let ends = time.checked_add(length)?;
        fragments.push(Fragment {
            first,
            last: next.checked_sub(1)?,
            from: time as f64 / ticks,
            to: ends as f64 / ticks,
        });
        (first, time) = (next, ends);
    }
    Some(fragments)
}

fn headers(named: &BTreeMap<String, String>) -> HeaderMap {
    let pair = |(name, value): (&String, &String)| {
        Some((name.parse::<HeaderName>().ok()?, value.parse::<HeaderValue>().ok()?))
    };
    named.iter().filter_map(pair).collect()
}

/// A file that is read in parts.
struct Remote<'a> {
    client: Client,
    link: &'a MediaLink,
}

impl Remote<'_> {
    async fn read(&self, first: u64, last: u64) -> Result<Vec<u8>> {
        let mut tries = 0;
        loop {
            match self.try_read(first, last).await {
                Err(_) if tries < 2 => tries += 1,
                done => return done,
            }
            tokio::time::sleep(Duration::from_millis(600 * tries)).await;
        }
    }

    async fn try_read(&self, first: u64, last: u64) -> Result<Vec<u8>> {
        let request = self.client.get(&self.link.url).header(RANGE, format!("bytes={first}-{last}"));
        let answer = request.send().await?.error_for_status()?;
        let is_part = answer.status() == StatusCode::PARTIAL_CONTENT;
        let bytes = answer.bytes().await?;
        if is_part && bytes.len() as u64 == last - first + 1 {
            Ok(bytes.to_vec())
        } else {
            Err(Error::Unanswered("a part of the video is missing".into()))
        }
    }
}

/// Downloads the fragments that play between two seconds. Times in the new file are those of the
/// original video.
pub(crate) async fn download(link: &MediaLink, from: f64, to: f64, target: &Path) -> Result<()> {
    link.wait_until_usable().await;
    let client = Client::builder().timeout(PATIENCE).default_headers(headers(&link.headers)).build()?;
    let remote = Remote { client, link };
    let head = remote.read(0, link.size.unwrap_or(u64::MAX).clamp(1, HEAD_BYTES) - 1).await?;
    let missing = || Error::internal("the file has no index");
    let (fragments, start) = index(&head).ok_or_else(missing)?;
    let mut wanted = fragments.iter().filter(|fragment| fragment.to > from && fragment.from < to);
    let first = *wanted.next().ok_or_else(|| Error::internal("this part is outside the video"))?;
    let last = wanted.next_back().unwrap_or(&first).last;

    let requests: Vec<_> = (first.first..=last)
        .step_by(REQUEST_BYTES as usize)
        .map(|at| remote.read(at, last.min(at + REQUEST_BYTES - 1)))
        .collect();
    let mut parts = stream::iter(requests).buffered(AT_ONCE);
    let mut file = tokio::fs::File::create(target).await?;
    file.write_all(&head[..start]).await?;
    while let Some(part) = parts.try_next().await? {
        file.write_all(&part).await?;
    }
    file.flush().await?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::LazyLock;

    use super::*;
    use crate::{
        program::{self, tests::serve},
        youtube::MediaLink,
    };

    /// Twelve seconds of test picture, in one-second fragments with an index, like the files on YouTube.
    pub(crate) static VIDEO: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("v.mp4");
        let words = "-v error -f lavfi -i testsrc=s=64x64:r=10:d=12 -g 10 -c:v libx264 -movflags +dash+global_sidx+frag_keyframe+empty_moov";
        let done = std::process::Command::new("ffmpeg").args(words.split(' ')).arg(&file).status().unwrap();
        assert!(done.success());
        std::fs::read(file).unwrap()
    });

    #[tokio::test]
    async fn downloads_only_what_plays_in_between() {
        let whole = VIDEO.len();
        let server =
            serve(
                |path| if path == "/v" { (200, "video/mp4", VIDEO.clone()) } else { (403, "text/plain", Vec::new()) },
            )
            .await;
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("part.mp4");
        let link =
            |name: &str| MediaLink { url: format!("{server}{name}"), size: Some(whole as u64), ..MediaLink::default() };
        download(&link("v"), 5.2, 7.5, &target).await.unwrap();
        let size = std::fs::metadata(&target).unwrap().len() as usize;
        assert!(size < whole / 2, "{size} of {whole}");
        let start = program::first_packet(&target).await.unwrap().unwrap();
        assert!((4.9..5.3).contains(&start), "the times are those of the original: {start}");

        assert!(download(&link("v"), 50.0, 60.0, &target).await.is_err(), "outside the video");
        assert!(download(&link("refused"), 1.0, 2.0, &target).await.is_err());
    }
}
