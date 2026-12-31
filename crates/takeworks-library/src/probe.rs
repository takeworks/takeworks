//! Runs `ffprobe`, `ffmpeg` and `sips` to look inside the files the user brings.

use std::path::Path;

use serde_json::Value;
use takeworks_programs::command;

/// What is inside a media file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    /// Length, 0 when it is not known.
    pub seconds: f64,
    /// Whether there is anything to hear.
    pub has_sound: bool,
    /// Width and height as shown, after rotation.
    pub size: Option<(u32, u32)>,
    /// When a video was taken, if the camera wrote it: `2026-03-14 09:30`.
    pub taken: Option<String>,
    /// Title and artist written in a song: `Eyes In The Void by Scott Buckley`. Nothing without an artist.
    pub credit: Option<String>,
}

/// Looks inside a media file. An unreadable file gives an empty result.
pub fn probe(path: &Path) -> MediaInfo {
    let entries = "stream=codec_type,width,height:stream_disposition=attached_pic:stream_side_data=rotation:format=duration:format_tags=creation_time,com.apple.quicktime.creationdate,title,artist,TITLE,ARTIST";
    let output = command("ffprobe").args(["-v", "error", "-show_entries", entries, "-of", "json"]).arg(path).output();
    let info: Value = output.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    parse(&info)
}

fn parse(info: &Value) -> MediaInfo {
    let none = Vec::new();
    let streams = info["streams"].as_array().unwrap_or(&none);
    let seconds: f64 = info["format"]["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
    // a song's cover also looks like a video stream
    let picture = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"].as_i64().unwrap_or(0) == 0);
    let size = picture.map(|s| {
        let side = |key: &str| s[key].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        let turned = s["side_data_list"].as_array().into_iter().flatten().find_map(|d| d["rotation"].as_f64());
        let on_its_side = turned.is_some_and(|degrees| matches!(degrees.abs() as i64, 90 | 270));
        if on_its_side { (side("height"), side("width")) } else { (side("width"), side("height")) }
    });
    // Apple also writes the time of the place it was taken in, the other one is in UTC
    let written = |tag: &str| crate::taken::moment(info["format"]["tags"][tag].as_str()?);
    let taken = written("com.apple.quicktime.creationdate").or_else(|| written("creation_time"));
    let tag = |name: &str| {
        let (_, value) = info["format"]["tags"].as_object()?.iter().find(|(key, _)| key.eq_ignore_ascii_case(name))?;
        let line = value.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
        (!line.is_empty()).then(|| crate::text::limit(&line, 80))
    };
    let credit = tag("artist").and_then(|artist| Some(format!("{} by {artist}", tag("title")?)));
    MediaInfo {
        seconds: (seconds * 100.0).round() / 100.0,
        has_sound: streams.iter().any(|s| s["codec_type"] == "audio"),
        size,
        taken,
        credit,
    }
}

/// Writes a small JPEG of a picture, or of a video at `at` seconds. A failure only means there is no thumbnail.
pub(crate) fn thumbnail(source: &Path, target: &Path, at: Option<f64>) {
    let mut ffmpeg = command("ffmpeg");
    ffmpeg.args(["-v", "error", "-y"]);
    if let Some(at) = at {
        ffmpeg.args(["-ss", &format!("{at:.2}")]);
    }
    ffmpeg.arg("-i").arg(source);
    let mut size = "scale=480:480:force_original_aspect_ratio=decrease".to_owned();
    if at.is_some() {
        size += &format!(":{},format=yuv420p", crate::colour_options(source).replace("out_range=tv", "out_range=pc"));
    }
    ffmpeg.args(["-frames:v", "1", "-vf", &size]);
    ffmpeg.args(["-map_metadata", "-1", "-update", "1"]).arg(target);
    let done = ffmpeg.output().is_ok_and(|o| o.status.success());
    if !done && at.is_none() {
        // HEIC pictures: macOS can read them when ffmpeg cannot
        let _ =
            command("sips").args(["-s", "format", "jpeg", "-Z", "480"]).arg(source).arg("--out").arg(target).output();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn phone_videos_are_turned_and_covers_ignored() {
        let phone = json!({"streams": [{"codec_type": "video", "width": 1920, "height": 1080, "side_data_list": [{"rotation": -90}]}, {"codec_type": "audio"}], "format": {"duration": "3.337", "tags": {"creation_time": "2026-03-13T23:30:00.000000Z", "com.apple.quicktime.creationdate": "2026-03-14T06:30:00+0700"}}});
        assert_eq!(
            parse(&phone),
            MediaInfo {
                seconds: 3.34,
                has_sound: true,
                size: Some((1080, 1920)),
                taken: Some("2026-03-14 06:30".into()),
                credit: None
            }
        );
        let song = json!({"streams": [{"codec_type": "audio"}, {"codec_type": "video", "width": 600, "height": 600, "disposition": {"attached_pic": 1}}], "format": {"duration": "10"}});
        assert_eq!(parse(&song).size, None);
        assert_eq!(parse(&Value::Null), MediaInfo::default());
        let tagged =
            |tags: Value| parse(&json!({"streams": [{"codec_type": "audio"}], "format": {"tags": tags}})).credit;
        let credit = Some("Eyes In The Void by Scott Buckley".to_owned());
        assert_eq!(tagged(json!({"title": "Eyes In The Void", "artist": "Scott  Buckley"})), credit);
        assert_eq!(tagged(json!({"TITLE": "Eyes In The Void", "ARTIST": "Scott Buckley"})), credit);
        assert_eq!(tagged(json!({"title": "Track 1"})), None);
    }
}
