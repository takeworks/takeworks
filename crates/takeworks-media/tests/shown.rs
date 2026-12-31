//! Copies of an earlier version get the mark of new ones, and not one picture of them changes.

use std::{fs, path::Path};

use takeworks_media::{Stop, mark_copies};
use takeworks_programs::{Run, arguments, command};

fn curve(file: &Path) -> String {
    let words = ["-v", "error", "-show_entries", "stream=color_transfer", "-of", "csv=p=0"];
    let output = command("ffprobe").args(words).arg(file).output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn pictures(file: &Path, raw: &Path) -> Vec<u8> {
    Run::ffmpeg(arguments!["-i", file, "-f", "rawvideo", raw]).wait(&Stop::default()).unwrap();
    fs::read(raw).unwrap()
}

#[test]
fn an_older_copy_is_marked_once_and_keeps_its_pictures() {
    let desk = tempfile::tempdir().unwrap();
    let (video, stop) = (desk.path(), Stop::default());
    assert_eq!(mark_copies(video, &stop).unwrap(), 0);
    let clips = video.join("web/clips");
    fs::create_dir_all(&clips).unwrap();
    let (old, raw) = (clips.join("old.mp4"), video.join("raw"));
    let tags =
        "testsrc=s=160x90:r=30:d=1,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
    let mut words = arguments!["-f", "lavfi", "-i", tags, "-c:v", "libx264", "-g", "15"];
    words.extend(arguments!["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    words.extend(arguments!["-movflags", "+faststart", &old]);
    Run::ffmpeg(words).wait(&stop).unwrap();
    fs::write(clips.join("damaged.mp4"), "nothing").unwrap();
    let before = (curve(&old), pictures(&old, &raw), fs::metadata(&old).unwrap().len());
    assert_eq!(before.0, "bt709");

    assert_eq!(mark_copies(video, &stop).unwrap(), 1);
    assert_eq!(curve(&old), "iec61966-2-1");
    assert!(pictures(&old, &raw) == before.1);
    // a window may be reading it: everything is still in the same place
    assert_eq!(fs::metadata(&old).unwrap().len(), before.2);
    assert_eq!(mark_copies(video, &stop).unwrap(), 0);
    assert_eq!(fs::read(clips.join("damaged.mp4")).unwrap(), b"nothing");
    assert_eq!(fs::read_dir(clips).unwrap().count(), 2);
}
