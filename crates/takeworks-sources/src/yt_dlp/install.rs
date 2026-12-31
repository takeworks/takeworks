//! Fetches yt-dlp from its own releases, checks it, and keeps the newest version that works.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use futures_util::StreamExt;
use regex::Regex;
use reqwest::{Client, redirect::Policy};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use crate::{Error, Result, Steps, program};

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
/// The unpacked form: the single file unpacks itself at every start, which takes ten seconds on a Mac.
pub(super) const ASSET: &str = if cfg!(windows) { "yt-dlp_win.zip" } else { "yt-dlp_macos.zip" };
pub(super) const PROGRAM: &str = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp_macos" };
const SUMS: &str = "SHA2-256SUMS";
/// Which version is in use, and when a newer one was last looked for.
const CURRENT: &str = "current.json";
/// Start of the name of a folder that is still being filled.
const UNFINISHED: &str = ".new-";

const MEGABYTE: u64 = 1_000_000;
const MAX_DOWNLOAD: u64 = 200 * MEGABYTE;
const MAX_UNPACKED: u64 = 600 * MEGABYTE;
const BETWEEN_LOOKS: Duration = Duration::from_secs(24 * 60 * 60);
/// How long nothing may arrive.
const PATIENCE: Duration = Duration::from_secs(30);
/// The first start is slow, because the system checks a new program.
const FIRST_START: Duration = Duration::from_secs(90);

static VERSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{4}\.\d{2}\.\d{2}(?:\.\d{1,6})?$").unwrap());

#[derive(Debug, Serialize, Deserialize)]
struct Current {
    version: String,
    /// Seconds since 1970.
    looked: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn not_fetched(e: impl Into<Error>) -> Error {
    Error::ReaderNotFetched(Box::new(e.into()))
}

/// The folder with the program.
#[derive(Debug)]
pub(super) struct Install {
    folder: PathBuf,
    releases: String,
}

impl Install {
    pub fn new(folder: PathBuf) -> Self {
        Self::from(folder, RELEASES.to_owned())
    }

    /// Fetches from somewhere else. Only tests do.
    pub fn from(folder: PathBuf, releases: String) -> Self {
        Self { folder, releases }
    }

    /// Where the program keeps what it wants to remember.
    pub fn cache(&self) -> PathBuf {
        self.folder.join("cache")
    }

    fn state(&self) -> Option<Current> {
        let state: Current = serde_json::from_slice(&fs::read(self.folder.join(CURRENT)).ok()?).ok()?;
        VERSION.is_match(&state.version).then_some(state)
    }

    fn remember(&self, version: &str) -> Result<()> {
        let state = Current { version: version.to_owned(), looked: now() };
        let mut file = tempfile::Builder::new().prefix(UNFINISHED).tempfile_in(&self.folder)?;
        file.write_all(&serde_json::to_vec(&state).map_err(Error::internal)?)?;
        file.persist(self.folder.join(CURRENT)).map_err(|e| Error::internal(e.error))?;
        Ok(())
    }

    fn program_of(&self, version: &str) -> PathBuf {
        self.folder.join(version).join(PROGRAM)
    }

    /// The program in use.
    pub fn current(&self) -> Option<PathBuf> {
        Some(self.program_of(&self.state()?.version)).filter(|program| program.is_file())
    }

    /// Fetches the newest version, whatever is here.
    pub async fn fetch_latest(&self, steps: &Steps) -> Result<PathBuf> {
        steps.say("Getting the video reader");
        let version = self.latest().await?;
        self.fetch(&version, steps).await
    }

    /// Fetches a newer version when there is one. Looks at most once a day.
    pub async fn update(&self, steps: &Steps) -> Result<Option<PathBuf>> {
        let Some(Current { version, looked }) = self.state() else { return Ok(None) };
        if now().abs_diff(looked) < BETWEEN_LOOKS.as_secs() {
            return Ok(None);
        }
        self.remember(&version)?;
        let latest = self.latest().await?;
        // versions are dates, so they sort like text
        if latest <= version { Ok(None) } else { self.fetch(&latest, steps).await.map(Some) }
    }

    fn client(&self) -> Result<Client> {
        let is_test = !self.releases.starts_with("https://");
        let policy = Policy::custom(move |attempt| {
            let host = attempt.url().host_str().unwrap_or_default();
            let is_github = host == "github.com" || host.ends_with(".githubusercontent.com");
            if attempt.previous().len() > 5 || !(is_github || is_test) { attempt.stop() } else { attempt.follow() }
        });
        let client = Client::builder().https_only(!is_test).redirect(policy);
        client.connect_timeout(PATIENCE).read_timeout(PATIENCE).build().map_err(not_fetched)
    }

    /// The newest version. Its page redirects to one with the version in the address.
    async fn latest(&self) -> Result<String> {
        let page = self.client()?.head(format!("{}/latest", self.releases)).send().await;
        let page = page.and_then(reqwest::Response::error_for_status).map_err(not_fetched)?;
        let version = page.url().path().rsplit('/').next().unwrap_or_default().to_owned();
        if VERSION.is_match(&version) {
            Ok(version)
        } else {
            Err(not_fetched(Error::Unanswered("the release page has no version".into())))
        }
    }

    /// The checksum that the release itself gives for our file.
    async fn checksum(&self, client: &Client, version: &str) -> Result<String> {
        let list = async {
            let answer = client.get(format!("{}/download/{version}/{SUMS}", self.releases)).send().await?;
            answer.error_for_status()?.text().await
        };
        let list = list.await.map_err(not_fetched)?;
        let sum = list.lines().find_map(|line| line.strip_suffix(ASSET)?.strip_suffix([' ', '*'])).map(str::trim);
        let sum = sum.filter(|sum| sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()));
        sum.map(str::to_lowercase).ok_or(Error::ReaderNotGenuine)
    }

    async fn fetch(&self, version: &str, steps: &Steps) -> Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        self.clear_unfinished();
        let client = self.client()?;
        let checksum = self.checksum(&client, version).await?;
        // goes away with everything in it unless it is moved at the end
        let new = tempfile::Builder::new().prefix(UNFINISHED).tempdir_in(&self.folder)?;
        let archive = new.path().join(ASSET);
        self.download(&client, version, &checksum, &archive, steps).await?;
        steps.say("Opening the video reader");
        let new = tokio::task::spawn_blocking(move || unpack(new, &archive)).await.map_err(Error::internal)??;
        let program = new.path().join(PROGRAM);
        let answer = program::run(&program, ["--version"], FIRST_START).await;
        let answer = answer.map_err(|e| Error::ReaderBroken(Box::new(e)))?;
        if String::from_utf8_lossy(&answer.output).trim() != version {
            return Err(Error::ReaderBroken(takeworks_programs::last_words(&answer.errors).into()));
        }

        let before = self.state().map(|state| state.version);
        let home = self.folder.join(version);
        if home.exists() {
            fs::remove_dir_all(&home)?;
        }
        fs::rename(new.path(), &home)?;
        self.remember(version)?;
        // another video may still be using the version before this one
        self.clear_older([version, before.as_deref().unwrap_or(version)]);
        Ok(self.program_of(version))
    }

    async fn download(
        &self,
        client: &Client,
        version: &str,
        checksum: &str,
        target: &Path,
        steps: &Steps,
    ) -> Result<()> {
        let answer = client.get(format!("{}/download/{version}/{ASSET}", self.releases)).send().await;
        let answer = answer.and_then(reqwest::Response::error_for_status).map_err(not_fetched)?;
        let expected = answer.content_length();
        if expected.is_some_and(|size| size > MAX_DOWNLOAD) {
            return Err(Error::ReaderNotGenuine);
        }
        let (mut hash, mut size, mut shown) = (Sha256::new(), 0, None);
        let mut file = fs::File::create(target)?;
        let mut parts = answer.bytes_stream();
        while let Some(part) = parts.next().await {
            let part = part.map_err(not_fetched)?;
            size += part.len() as u64;
            if size > MAX_DOWNLOAD {
                return Err(Error::ReaderNotGenuine);
            }
            hash.update(&part);
            file.write_all(&part)?;
            let megabytes = size / MEGABYTE;
            if let Some(all) = expected.map(|all| all.div_ceil(MEGABYTE))
                && shown.replace(megabytes) != Some(megabytes)
            {
                steps.say(format!("Getting the video reader, {megabytes} of {all} MB"));
            }
        }
        if expected.is_some_and(|expected| expected != size) || format!("{:x}", hash.finalize()) != checksum {
            return Err(Error::ReaderNotGenuine);
        }
        Ok(())
    }

    /// Left behind when the app was closed in the middle.
    fn clear_unfinished(&self) {
        self.clear(|name| name.starts_with(UNFINISHED));
    }

    fn clear_older(&self, kept: [&str; 2]) {
        self.clear(|name| VERSION.is_match(name) && !kept.contains(&name));
    }

    /// Removes folders of this program. Failing to only wastes space.
    fn clear(&self, is_waste: impl Fn(&str) -> bool) {
        for entry in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            if entry.file_name().to_str().is_some_and(&is_waste) {
                let path = entry.path();
                let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
            }
        }
    }
}

/// Unpacks the checked archive next to itself and removes it.
fn unpack(folder: TempDir, archive: &Path) -> Result<TempDir> {
    let broken = |e: zip::result::ZipError| Error::ReaderBroken(Box::new(e));
    let mut files = zip::ZipArchive::new(fs::File::open(archive)?).map_err(broken)?;
    let mut left = MAX_UNPACKED;
    for i in 0..files.len() {
        let mut file = files.by_index(i).map_err(broken)?;
        // a name that leads out of the folder has no place here
        let target = folder.path().join(file.enclosed_name().ok_or(Error::ReaderNotGenuine)?);
        if file.is_dir() {
            fs::create_dir_all(target)?;
            continue;
        }
        fs::create_dir_all(target.parent().unwrap_or(folder.path()))?;
        let written = std::io::copy(&mut file.by_ref().take(left + 1), &mut fs::File::create(&target)?)?;
        left = left.checked_sub(written).ok_or(Error::ReaderNotGenuine)?;
    }
    drop(files);
    fs::remove_file(archive)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let program = folder.path().join(PROGRAM);
        fs::set_permissions(program, fs::Permissions::from_mode(0o755)).map_err(|e| Error::ReaderBroken(e.into()))?;
    }
    Ok(folder)
}
