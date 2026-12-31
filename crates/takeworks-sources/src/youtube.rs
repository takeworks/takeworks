//! What a video on YouTube says, and its picture and sound.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use reqwest::header::USER_AGENT;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{
    Error, Result, Site, Source, Steps, YtDlp, cut,
    downloaded::{PICTURE, SOUND},
    fragments, program,
};

const YOUTUBE: &str = "YouTube";
const DETAILS_PATIENCE: Duration = Duration::from_secs(90);
/// Bigger pictures are not used. This is the shorter side, so a Short may be 1080x1920.
const MAX_SIDE: f64 = 1080.0;
/// Letters of a transcript that become a source, and the fewest that say something.
const MAX_TRANSCRIPT: usize = 20_000;
const MIN_TRANSCRIPT: usize = 200;
/// From a longer reference video only the start is learned.
const LONG_REFERENCE: f64 = 180.0;
const LEARNED_PART: u32 = 90;

/// What yt-dlp says about a video. Any field may be missing.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Details {
    #[serde(rename = "_type")]
    kind: Option<String>,
    title: Option<String>,
    channel: Option<String>,
    uploader: Option<String>,
    webpage_url: Option<String>,
    duration: Option<f64>,
    license: Option<String>,
    language: Option<String>,
    is_live: Option<bool>,
    subtitles: Option<Map<String, Value>>,
    automatic_captions: Option<Map<String, Value>>,
    formats: Option<Vec<Format>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Format {
    url: Option<String>,
    protocol: Option<String>,
    container: Option<String>,
    vcodec: Option<String>,
    acodec: Option<String>,
    width: Option<f64>,
    height: Option<f64>,
    tbr: Option<f64>,
    abr: Option<f64>,
    language_preference: Option<f64>,
    has_drm: Option<Value>,
    filesize: Option<u64>,
    available_at: Option<f64>,
    http_headers: Option<BTreeMap<String, String>>,
}

/// A direct link to the picture or the sound of a video. It works for a few hours.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaLink {
    /// Address.
    pub url: String,
    /// What to send with the request.
    pub headers: BTreeMap<String, String>,
    /// Bytes.
    pub size: Option<u64>,
    /// Before this moment, in seconds since 1970, the link is refused.
    pub usable_from: Option<f64>,
}

impl MediaLink {
    pub(crate) async fn wait_until_usable(&self) {
        const LONGEST: f64 = 60.0;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64();
        let wait = self.usable_from.map_or(0.0, |from| from - now);
        if wait > 0.0 {
            tokio::time::sleep(Duration::from_secs_f64(wait.min(LONGEST) + 0.3)).await;
        }
    }
}

/// A video on YouTube.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct YouTubeVideo {
    /// Title.
    pub title: String,
    /// Who published it.
    pub channel: String,
    /// Length in seconds.
    pub duration: f64,
    /// Whether it may be reused under a Creative Commons licence.
    pub creative_commons: bool,
    /// Language code, such as `en`. Empty when unknown.
    pub language: String,
    /// Every caption with the second it is said at. Empty without captions.
    pub words: Vec<(f64, String)>,
    /// The picture, when parts of it can be downloaded directly.
    pub picture: Option<MediaLink>,
    /// The sound, likewise.
    pub sound: Option<MediaLink>,
}

/// A downloaded video to learn from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceVideo {
    /// The downloaded file.
    pub file: PathBuf,
    /// Address.
    pub url: String,
    /// Title.
    pub name: String,
    /// Who published it.
    pub channel: String,
    /// Name of the site.
    pub site: String,
    /// Length in seconds.
    pub duration: f64,
}

/// Whether a format is a plain file that may be read.
fn is_direct(format: &Format) -> bool {
    format.protocol.as_deref() == Some("https")
        && format.url.as_deref().is_some_and(|url| !url.is_empty())
        && matches!(format.has_drm, None | Some(Value::Null | Value::Bool(false)))
}

impl Format {
    fn link(&self) -> MediaLink {
        MediaLink {
            url: self.url.clone().unwrap_or_default(),
            headers: self.http_headers.clone().unwrap_or_default(),
            size: self.filesize,
            usable_from: self.available_at,
        }
    }
}

impl Format {
    /// Pixels along the shorter side, 0 when YouTube does not say.
    fn shorter_side(&self) -> f64 {
        let height = self.height.unwrap_or(0.0);
        self.width.map_or(height, |width| width.min(height))
    }
}

/// The best of some formats. Later ones win a tie, as yt-dlp lists the better ones last.
fn best<'a>(formats: impl Iterator<Item = &'a Format>, value: impl Fn(&Format) -> (f64, f64)) -> Option<MediaLink> {
    let order = |a: &&Format, b: &&Format| {
        let (a, b) = (value(a), value(b));
        a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
    };
    formats.max_by(order).map(Format::link)
}

/// The start of a language code: `en` of `en-GB`.
fn family(language: &str) -> &str {
    language.split('-').next().unwrap_or_default()
}

/// Captions with their times, in the form YouTube itself uses.
fn timed(captions: &Value) -> Vec<(f64, String)> {
    let events = captions["events"].as_array().into_iter().flatten();
    let pieces = events.flat_map(|event| {
        let start = event["tStartMs"].as_f64().unwrap_or(0.0);
        event["segs"].as_array().into_iter().flatten().map(move |piece| (start, piece))
    });
    let words = pieces.filter_map(|(start, piece)| {
        let word = piece["utf8"].as_str()?.trim();
        let after = piece["tOffsetMs"].as_f64().unwrap_or(0.0);
        (!word.is_empty()).then(|| ((start + after) / 1000.0, word.to_owned()))
    });
    words.collect()
}

/// Captions as one running text.
fn running(captions: &Value) -> String {
    let events = captions["events"].as_array().into_iter().flatten();
    let line = |event: &Value| -> String {
        event["segs"].as_array().into_iter().flatten().filter_map(|piece| piece["utf8"].as_str()).collect()
    };
    let lines: Vec<String> = events.map(line).collect();
    lines.join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
}

impl Details {
    fn read(printed: &[u8]) -> Option<Self> {
        serde_json::from_slice(printed).ok()
    }

    fn formats(&self) -> impl Iterator<Item = &Format> {
        self.formats.iter().flatten()
    }

    fn picture(&self) -> Option<MediaLink> {
        let fits = |f: &&Format| {
            is_direct(f)
                && f.vcodec.as_deref().is_some_and(|codec| codec.starts_with("avc1"))
                && f.container.as_deref() == Some("mp4_dash")
                && f.shorter_side() <= MAX_SIDE
        };
        best(self.formats().filter(fits), |f| (f.shorter_side(), f.tbr.unwrap_or(0.0)))
    }

    fn sound(&self) -> Option<MediaLink> {
        let fits = |f: &&Format| {
            is_direct(f)
                && f.acodec.as_deref().is_some_and(|codec| codec.starts_with("mp4a"))
                && f.container.as_deref() == Some("m4a_dash")
        };
        best(self.formats().filter(fits), |f| (f.language_preference.unwrap_or(0.0), f.abr.unwrap_or(0.0)))
    }

    /// Captions made by people.
    fn own(&self) -> impl Iterator<Item = (&str, &Value)> {
        let all = self.subtitles.iter().flatten().map(|(language, track)| (language.as_str(), track));
        all.filter(|(language, _)| *language != "live_chat")
    }

    /// Captions made by YouTube, in the language that is spoken.
    fn automatic(&self) -> Option<&Value> {
        let all = self.automatic_captions.as_ref()?;
        let spoken = all.iter().find(|(language, _)| language.ends_with("-orig")).map(|(_, track)| track);
        spoken.or_else(|| all.get(self.language.as_deref()?))
    }

    /// Automatic captions have a time for every word, so cutting prefers them.
    fn for_cutting(&self) -> Option<&Value> {
        let language = self.language.as_deref().unwrap_or_default();
        let same = || self.own().find(|(found, _)| *found == language);
        self.automatic().or_else(|| same().or_else(|| self.own().next()).map(|(_, track)| track))
    }

    /// Captions made by people read better.
    fn for_reading(&self) -> Option<&Value> {
        let language = family(self.language.as_deref().unwrap_or_default());
        let same = || self.own().find(|(found, _)| !language.is_empty() && family(found) == language);
        same().or_else(|| self.own().next()).map(|(_, track)| track).or_else(|| self.automatic())
    }

    async fn captions(&self, track: &Value) -> Result<Value> {
        let link = track.as_array().into_iter().flatten().find(|form| form["ext"] == "json3");
        let link = link.and_then(|form| form["url"].as_str()).ok_or(Error::CaptionsRefused)?;
        let agent = self.formats().filter_map(|f| f.http_headers.as_ref()?.get("User-Agent")).last();
        let client = reqwest::Client::builder().timeout(Duration::from_secs(40)).build()?;
        let mut request = client.get(link);
        if let Some(agent) = agent {
            request = request.header(USER_AGENT, agent);
        }
        let answer = request.send().await?.error_for_status()?.bytes().await?;
        serde_json::from_slice(&answer).map_err(|_| Error::CaptionsRefused)
    }

    fn channel(&self) -> String {
        let named = [&self.channel, &self.uploader].into_iter().flatten().find(|name| !name.is_empty());
        cut(named.map_or("", |name| name), 60)
    }

    fn describe(&self, words: Vec<(f64, String)>) -> YouTubeVideo {
        YouTubeVideo {
            title: cut(self.title.as_deref().unwrap_or_default(), 160),
            channel: self.channel(),
            duration: self.duration.unwrap_or(0.0),
            creative_commons: self.license.as_deref().unwrap_or_default().to_lowercase().contains("creative commons"),
            language: family(self.language.as_deref().unwrap_or_default()).to_owned(),
            words,
            picture: self.picture(),
            sound: self.sound(),
        }
    }
}

fn words(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

impl YtDlp {
    async fn details(&self, steps: &Steps, url: &str) -> Result<Option<Details>> {
        let answer = self.run(steps, &words(&["--skip-download", "-J"]), url, DETAILS_PATIENCE).await?;
        // it is about the network, not the video, so "private or blocked" would send people the wrong way
        if !answer.succeeded && answer.errors.contains("not a bot") {
            return Err(Error::AskedForProof);
        }
        Ok(Details::read(&answer.output).filter(|_| answer.succeeded))
    }

    /// Everything about a YouTube video that cutting needs.
    pub async fn youtube(&self, steps: &Steps, url: &str) -> Result<YouTubeVideo> {
        let refused = Error::VideoRefused { site: YOUTUBE };
        let details = self.details(steps, url).await?.ok_or(refused)?;
        let captions = match details.for_cutting() {
            Some(track) => details.captions(track).await.unwrap_or_default(),
            None => Value::Null,
        };
        Ok(details.describe(timed(&captions)))
    }

    /// What is said in a YouTube video, as a source. No picture or sound is downloaded.
    pub async fn transcript(&self, steps: &Steps, url: &str) -> Result<Source> {
        let details = self.details(steps, url).await?.ok_or(Error::NoCaptions)?;
        let track = details.for_reading().ok_or(Error::NoCaptions)?;
        let captions = details.captions(track).await.map_err(|e| match e {
            Error::Unanswered(_) => Error::YouTubeSilent,
            other => other,
        })?;
        let text = running(&captions);
        if text.chars().count() < MIN_TRANSCRIPT {
            return Err(Error::NoSpeech);
        }
        let title = cut(details.title.as_deref().unwrap_or(url), 140);
        let channel = cut(details.channel.as_deref().unwrap_or_default(), 40);
        let title = format!("{title} ({YOUTUBE}, {channel})");
        Ok(Source { url: url.to_owned(), title, text: cut(&text, MAX_TRANSCRIPT) })
    }

    /// Downloads the seconds `from` to `to` into `folder`: the picture and the sound as two files.
    /// Returns the second of the original video at which the files start counting.
    pub async fn download_part(
        &self,
        steps: &Steps,
        url: &str,
        links: (Option<MediaLink>, Option<MediaLink>),
        (from, to): (f64, f64),
        folder: &Path,
    ) -> Result<f64> {
        const TRIES: u32 = 3;
        let (mut picture, mut sound) = links;
        for i in 1..=TRIES {
            match by_fragments(picture.as_ref(), sound.as_ref(), (from, to), folder).await {
                Ok(()) => return Ok(0.0),
                Err(e) => takeworks_video::diagnostic!("direct download failed: {e}"),
            }
            tokio::time::sleep(Duration::from_millis(1500) * i).await;
            // YouTube sometimes refuses a link it has just given
            match self.details(steps, url).await {
                Ok(Some(details)) => (picture, sound) = (details.picture(), details.sound()),
                // the slow way may still work
                Ok(None) | Err(Error::AskedForProof) => {}
                Err(e) => return Err(e),
            }
        }
        self.as_if_watching(steps, url, (from, to), folder).await?;
        Ok(from)
    }

    /// The slow way, which works when the direct links do not.
    async fn as_if_watching(&self, steps: &Steps, url: &str, (from, to): (f64, f64), folder: &Path) -> Result<()> {
        const PATIENCE: Duration = Duration::from_secs(1500);
        let whole = folder.join("source.part.mp4");
        // for yt-dlp too, "res" is the shorter side
        let formats = "bv*[vcodec^=avc1]+ba[ext=m4a]/b";
        let section = format!("*{from}-{to}");
        let mut arguments = words(&["-q", "-S", "res:1080", "-f", formats, "--download-sections", &section]);
        arguments.extend(words(&[
            "--force-keyframes-at-cuts",
            "--force-overwrites",
            "--merge-output-format",
            "mp4",
            "-o",
        ]));
        arguments.push(whole.clone().into());
        for _ in 0..2 {
            if self.run(steps, &arguments, url, PATIENCE).await?.succeeded && whole.is_file() {
                let input = [OsString::from("-i"), whole.clone().into()].into_iter();
                let settings = words(&["-map", "0:a:0", "-c:a", "aac", "-b:a", "192k"]);
                program::ffmpeg(input.chain(settings).chain([folder.join(SOUND).into()]), PATIENCE).await?;
                tokio::fs::rename(whole, folder.join(PICTURE)).await?;
                return Ok(());
            }
        }
        Err(Error::PartRefused)
    }

    /// Downloads a video to learn a template from, at most its first 90 seconds when it is long.
    pub async fn reference(&self, steps: &Steps, url: &str, folder: &Path) -> Result<ReferenceVideo> {
        let site = Site::of(url).ok_or(Error::NotOneVideo)?;
        let refused = || match site {
            Site::Instagram => Error::LoginNeeded(site.name()),
            Site::YouTube | Site::TikTok => Error::VideoRefused { site: site.name() },
        };
        let details = self.details(steps, url).await?.ok_or_else(refused)?;
        let duration = details.duration.filter(|seconds| *seconds > 0.0);
        let is_single = !details.is_live.unwrap_or(false) && details.kind.as_deref() != Some("playlist");
        let duration = duration.filter(|_| is_single).ok_or(Error::NotOneVideo)?;
        steps.say(format!("Getting the video from {}", site.name()));

        let mut arguments = words(&["-q", "-S", "res:720,vcodec:h264", "-f", "bv*+ba/b", "--max-filesize", "400M"]);
        if duration > LONG_REFERENCE {
            arguments.extend(["--download-sections".into(), format!("*0-{LEARNED_PART}").into()]);
        }
        arguments.extend(words(&["--merge-output-format", "mp4", "--force-overwrites", "-o"]));
        arguments.push(folder.join("source.%(ext)s").into());
        for _ in 0..2 {
            let answer = self.run(steps, &arguments, url, Duration::from_secs(300)).await?;
            if let Some(file) = downloaded(folder).filter(|_| answer.succeeded) {
                let page = details.webpage_url.as_deref().filter(|page| Site::of(page).is_some());
                let title = details.title.as_deref().unwrap_or_default();
                return Ok(ReferenceVideo {
                    file,
                    url: page.unwrap_or(url).to_owned(),
                    name: cut(&title.split_whitespace().collect::<Vec<_>>().join(" "), 120),
                    channel: details.channel().trim().to_owned(),
                    site: site.name().to_owned(),
                    duration: (duration * 10.0).round() / 10.0,
                });
            }
        }
        Err(refused())
    }
}

fn downloaded(folder: &Path) -> Option<PathBuf> {
    let files = std::fs::read_dir(folder).ok()?.flatten().map(|entry| entry.path());
    files.into_iter().find(|file| file.file_stem().is_some_and(|name| name == "source"))
}

/// The fast way: only the bytes that are needed. Times in the files are those of the original video.
async fn by_fragments(
    picture: Option<&MediaLink>,
    sound: Option<&MediaLink>,
    (from, to): (f64, f64),
    folder: &Path,
) -> Result<()> {
    let (Some(picture), Some(sound)) = (picture, sound) else {
        return Err(Error::internal("this video has no direct links"));
    };
    let file = folder.join(PICTURE);
    let sound_file = folder.join(SOUND);
    let picture = fragments::download(picture, from, to, &file);
    tokio::try_join!(picture, fragments::download(sound, from, to, &sound_file))?;
    let start = program::first_packet(&file).await?;
    if start.is_some_and(|start| (start - from).abs() < 30.0) {
        Ok(())
    } else {
        Err(Error::internal("the times in the file do not fit"))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// Which captions are used for cutting and for reading, and the words in them.
    pub(crate) fn captions(details: &Value, track: &Value) -> Value {
        let details: Details = serde_json::from_value(details.clone()).unwrap();
        let named = |track: &Value| {
            let link = track.as_array()?.iter().find(|form| form["ext"] == "json3")?["url"].as_str()?;
            Some(link.rsplit('/').next()?.to_owned())
        };
        let cutting = details.for_cutting().and_then(named);
        let words = if cutting.is_some() { timed(track) } else { Vec::new() };
        let own =
            details.for_reading().and_then(|chosen| details.own().find(|(_, track)| std::ptr::eq(*track, chosen)));
        let automatic = || {
            let chosen = details.for_reading()?;
            let all = details.automatic_captions.as_ref()?;
            all.iter().find(|(_, track)| std::ptr::eq(*track, chosen)).map(|(language, _)| format!("auto {language}"))
        };
        let reading = own.map(|(language, _)| format!("own {language}")).or_else(automatic);
        json!({"cutting": cutting, "words": words, "reading": reading})
    }

    /// The links chosen for the picture and the sound. The old code gave up when one was missing.
    pub(crate) fn streams(details: &Value) -> Value {
        let details: Details = serde_json::from_value(details.clone()).unwrap();
        match (details.picture(), details.sound()) {
            (Some(picture), Some(sound)) => json!([picture.url, sound.url]),
            _ => json!([null, null]),
        }
    }

    #[test]
    fn a_short_may_be_taller_than_a_wide_video() {
        let format = |name: &str, width: u32, height: u32| {
            json!({"url": format!("https://v.example/{name}"), "protocol": "https", "container": "mp4_dash",
                   "vcodec": "avc1.64", "acodec": "none", "width": width, "height": height})
        };
        let chosen = |formats: Value| {
            let details: Details = serde_json::from_value(json!({"formats": formats})).unwrap();
            details.picture().map(|link| link.url.rsplit('/').next().unwrap().to_owned())
        };
        let upright = json!([format("small", 608, 1080), format("full", 1080, 1920), format("huge", 2160, 3840)]);
        assert_eq!(chosen(upright).as_deref(), Some("full"));
        let wide = json!([format("small", 1280, 720), format("full", 1920, 1080), format("huge", 2560, 1440)]);
        assert_eq!(chosen(wide).as_deref(), Some("full"));
    }

    #[test]
    fn half_an_answer_is_still_read() {
        let details = Details::read(br#"{"title": null, "formats": [{}], "extra": 1}"#).unwrap();
        assert_eq!(details.describe(Vec::new()).channel, "");
        assert!(Details::read(b"").is_none());
        assert_eq!(running(&json!({"events": [{"segs": [{"utf8": "a "}, {"utf8": "b"}]}, {}]})), "a b");
    }

    #[cfg(unix)]
    mod with_a_stand_in {
        use super::*;
        use crate::{program::tests::serve, yt_dlp::tests::fake};

        async fn ask(script: &str) -> (YtDlp, tempfile::TempDir) {
            let folder = tempfile::tempdir().unwrap();
            (fake(folder.path(), script), folder)
        }

        #[tokio::test]
        async fn a_transcript_becomes_a_source() {
            let server = serve(|path| match path {
                "/long" => {
                    let words = json!({"events": [{"segs": [{"utf8": "ice floats ".repeat(3000)}]}]});
                    (200, "application/json", words.to_string().into_bytes())
                }
                "/short" => (200, "application/json", br#"{"events": [{"segs": [{"utf8": "hm"}]}]}"#.to_vec()),
                _ => (429, "text/plain", Vec::new()),
            })
            .await;
            let read = async |captions: Value| {
                let details = json!({"title": "On ice", "channel": "Cold", "subtitles": captions});
                let (reader, _folder) = ask(&format!("echo '{details}'")).await;
                reader.transcript(&Steps::silent(), "https://youtu.be/x").await
            };
            let track = |name: &str| json!({"en": [{"ext": "json3", "url": format!("{server}{name}")}]});
            let source = read(track("long")).await.unwrap();
            assert_eq!((source.title.as_str(), source.text.len()), ("On ice (YouTube, Cold)", MAX_TRANSCRIPT));
            assert!(matches!(read(track("short")).await, Err(Error::NoSpeech)));
            assert!(matches!(read(track("refused")).await, Err(Error::YouTubeSilent)));
            assert!(matches!(read(json!({})).await, Err(Error::NoCaptions)));
        }

        #[tokio::test]
        async fn a_reference_has_to_be_one_video() {
            let refused = async |script: &str, url: &str| {
                let (reader, folder) = ask(script).await;
                reader.reference(&Steps::silent(), url, folder.path()).await.unwrap_err()
            };
            let live = r#"echo '{"is_live": true, "duration": 5}'"#;
            assert!(matches!(refused(live, "https://youtu.be/x").await, Error::NotOneVideo));
            let private = "echo 'Private video' >&2; exit 1";
            assert!(matches!(refused(private, "https://youtu.be/x").await, Error::VideoRefused { site: "YouTube" }));
            assert!(matches!(refused(private, "https://instagram.com/reel/x").await, Error::LoginNeeded("Instagram")));
            let robot = "echo 'Sign in to confirm you’re not a bot.' >&2; exit 1";
            assert!(matches!(refused(robot, "https://youtu.be/x").await, Error::AskedForProof));
            assert!(matches!(refused(live, "https://example.com/x").await, Error::NotOneVideo));
        }

        #[tokio::test]
        async fn a_part_falls_back_to_the_slow_way() {
            // the direct links are refused, then the program itself downloads
            let made = tempfile::tempdir().unwrap();
            let video = made.path().join("v.mp4");
            let words = "-f lavfi -i testsrc=s=64x64:r=10:d=2 -f lavfi -i sine=d=2 -shortest".split(' ');
            program::ffmpeg(words.map(OsString::from).chain([video.clone().into()]), DETAILS_PATIENCE).await.unwrap();
            let script = format!(
                "for a; do last=$out; out=$a; [ \"$prev\" = -o ] && file=$a; prev=$a; done\n[ -n \"$file\" ] && cp '{}' \"$file\" || echo '{{\"formats\": []}}'",
                video.display()
            );
            let (reader, _folder) = ask(&script).await;
            let steps = Steps::silent();
            let target = made.path().join("part");
            std::fs::create_dir(&target).unwrap();
            let offset = reader.download_part(&steps, "https://youtu.be/x", (None, None), (60.0, 62.0), &target).await;
            assert_eq!(offset.unwrap(), 60.0);
            assert!(target.join(PICTURE).is_file() && target.join(SOUND).is_file());
        }
    }
}
