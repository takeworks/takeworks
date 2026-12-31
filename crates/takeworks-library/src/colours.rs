//! The colours of a video file. Phones film in HDR, everything the app makes is in the usual colours of the web.

use std::path::Path;

use serde_json::Value;
use takeworks_programs::command;

/// Pictures at least this high are in the colours of HD when a file does not say.
const HD: u64 = 720;

/// Options for the filter `scale` of `ffmpeg`, so that a picture of this file comes out in BT.709.
///
/// HDR is mapped the way screens without it show it: highlights keep their shape instead of turning white.
pub fn colour_options(path: &Path) -> String {
    let entries = "stream=height,width,color_transfer,color_primaries,color_space";
    let words = ["-v", "error", "-select_streams", "v:0", "-show_entries", entries, "-of", "json"];
    let output = command("ffprobe").args(words).arg(path).output();
    let info: Value = output.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or_default();
    options(&info["streams"][0])
}

fn options(stream: &Value) -> String {
    let named = |field: &str| stream[field].as_str().filter(|name| !matches!(*name, "unknown" | "reserved"));
    let mut options = "out_color_matrix=bt709:out_range=tv".to_owned();
    let is_hdr = matches!(named("color_transfer"), Some("arib-std-b67" | "smpte2084"));
    if is_hdr || named("color_primaries") == Some("bt2020") {
        options += ":out_primaries=bt709:out_transfer=bt709:intent=perceptual";
    }
    let short = stream["height"].as_u64().min(stream["width"].as_u64()).unwrap_or_default();
    if named("color_space").is_none() && short >= HD {
        options += ":in_color_matrix=bt709";
    }
    options
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_is_different_is_changed() {
        let usual = "out_color_matrix=bt709:out_range=tv";
        let of = |transfer: &str, primaries: &str, space: &str, height: u32| {
            let stream = json!({"width": 1920, "height": height, "color_transfer": transfer, "color_primaries": primaries, "color_space": space});
            options(&stream).strip_prefix(usual).unwrap().to_owned()
        };
        assert_eq!(of("bt709", "bt709", "bt709", 1080), "");
        assert!(of("arib-std-b67", "bt2020", "bt2020nc", 1080).contains("intent=perceptual"));
        assert!(of("smpte2084", "bt2020", "bt2020nc", 1080).contains("out_transfer=bt709"));
        assert_eq!(of("unknown", "unknown", "unknown", 1080), ":in_color_matrix=bt709");
        assert_eq!(of("unknown", "unknown", "unknown", 480), "");
    }
}
