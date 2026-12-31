use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Cases {
    captions: Vec<Caption>,
    srt: String,
    place: PathBuf,
    scenes: Vec<(String, String, u64, u64)>,
    sounds: Vec<(String, String, usize)>,
    xml: String,
}

#[test]
fn captions_and_timeline_are_written_like_before() {
    let cases: Cases = serde_json::from_str(include_str!("../../tests/fixtures/cases.json")).unwrap();
    assert_eq!(subtitles(&cases.captions), cases.srt);
    let part = |name: &String, file: &String| Part { name: name.clone(), file: file.clone() };
    let scenes: Vec<_> = cases.scenes.iter().map(|(name, file, a, b)| (part(name, file), *a, *b)).collect();
    let sounds: Vec<_> = cases.sounds.iter().map(|(name, file, channels)| (part(name, file), *channels)).collect();
    let size = Size { width: 1080, height: 1920 };
    let timeline = Timeline { name: "Trà & bánh", length: 300, size, scenes: &scenes, sounds: &sounds };
    assert_eq!(timeline.write(&cases.place), cases.xml);
}

/// Stands in for the recorder: a moving picture with a key frame at the start of every scene.
#[cfg(unix)]
const RECORDER: &str = r#"#!/bin/sh
[ "$1" = layers ] && [ -f "$2/index.html" ] && [ "$TAKEWORKS_FRAME_SIZE" = 64x64 ] || exit 1
mkdir "$3"
ffmpeg -v error -f lavfi -i "testsrc=s=64x64:r=30:d=$4" -c:v libx264 -force_key_frames "expr:eq(n,0)+eq(n,20)+eq(n,45)" "$3/a.mp4"
echo "file 'a.mp4'" > "$3/l.txt"
echo '[{"a": 0.5, "b": 1, "s": "Hi"}]' > "$3/cap.json"
"#;

#[cfg(unix)]
#[test]
fn a_video_becomes_a_folder_for_other_editors() {
    use std::os::unix::fs::PermissionsExt;

    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("v");
    for inside in ["web/khung", "build", "edit-package-1"] {
        fs::create_dir_all(video.join(inside)).unwrap();
    }
    fs::write(video.join("web/index.html"), "x").unwrap();
    let stop = Stop::default();
    let tone = |name: &str, filter: &str| {
        let words = arguments!["-f", "lavfi", "-i", filter, "-t", "2", "-ar", "48000", "-ac", "2"];
        Run::ffmpeg([words, arguments![video.join("build").join(name)]].concat()).wait(&stop).unwrap();
    };
    for name in ["voice.wav", "bed.wav", "pre.wav", "mix.wav"] {
        tone(name, "sine=f=300,volume=0.5,pan=stereo|c0=c0|c1=0.5*c0");
    }
    tone("fx.wav", "anullsrc");
    let recorder = folder.path().join("recorder");
    fs::write(&recorder, RECORDER).unwrap();
    fs::set_permissions(&recorder, fs::Permissions::from_mode(0o755)).unwrap();

    let scene = |start, name: &str| PackageScene { start, name: name.into() };
    let mut package = Package {
        video: video.clone(),
        id: "v".into(),
        name: "Trà & bánh".into(),
        duration: 2.0,
        frame: Size { width: 64, height: 64 },
        scenes: vec![scene(0.0, "Mở đầu"), scene(20.0 / 30.0, "???"), scene(1.5, "End"), scene(9.0, "Late")],
        language: PackageLanguage::English,
        recorder,
        recorder_settings: vec![("TAKEWORKS_FRAME_SIZE".into(), "64x64".into())],
    };
    let packed = package.write(&stop, &|_| ()).unwrap();
    // a scene without effects has no track for them, and the older package stays
    assert_eq!((packed.folder.as_str(), packed.scenes, packed.captions), ("edit-package-2", 3, 1));
    assert_eq!(packed.audio, ["Voice", "Music"]);
    let new = video.join("edit-package-2");
    let files =
        ["scenes/01-mo-dau.mp4", "scenes/02-canh.mp4", "scenes/03-end.mp4", "audio/voice.wav", "audio/music.wav"];
    for file in files.iter().chain(&["subtitles.srt", "READ-ME-FIRST.txt", "tra-banh.xml"]) {
        assert!(new.join(file).is_file(), "{file}");
    }
    assert_eq!(count_frames(&new.join("scenes/02-canh.mp4"), &stop).unwrap(), 25);
    assert!(fs::read_to_string(new.join("READ-ME-FIRST.txt")).unwrap().contains("Import, choose tra-banh.xml"));
    let timeline = fs::read_to_string(new.join("tra-banh.xml")).unwrap();
    assert!(timeline.contains("edit-package-2/scenes/02-canh.mp4</pathurl>"));
    assert!(!video.join("package.part").exists());

    // the recorder fails: nothing is left behind
    package.recorder_settings.clear();
    assert!(package.write(&stop, &|_| ()).is_err());
    assert!(!video.join("package.part").exists() && !video.join("edit-package-3").exists());
}
