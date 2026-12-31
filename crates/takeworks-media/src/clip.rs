//! Parts of the user's own files, ready for the page. The original is never changed.

use std::{
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use image::{RgbImage, codecs::jpeg::JpegEncoder, imageops};
use takeworks_library::{Footage, FootageKind, colour_options, probe, slug};
use takeworks_programs::{Error as ProgramError, Run, Stop, arguments};
use takeworks_video::Clip;

use crate::{
    Error, Result, digits, remove_folder,
    shown::{COPY_COLOURS, COPY_TAGS},
};

/// Plays clips on the page, frame by frame.
const PLAYER: &str = "footage.js";
const SHORTEST: f64 = 0.3;
const LONGEST: f64 = 180.0;

/// Pictures in a contact sheet, and in one of its rows.
const MOMENTS: usize = 12;
const IN_A_ROW: usize = 4;
/// The size of one picture and its time, in pixels.
const CELL: (u32, u32) = (360, 400);

/// `path/clips/name.mp4` for a video, the sound in `build` otherwise.
pub(crate) fn clip_file(video: &Path, clip: &str, kind: FootageKind) -> std::path::PathBuf {
    match kind {
        FootageKind::Video => video.join("web/clips").join(format!("{clip}.mp4")),
        FootageKind::Image => video.join("web/clips").join(format!("{clip}.jpg")),
        FootageKind::Audio => video.join("build").join(format!("clip-{clip}.wav")),
    }
}

pub(crate) fn base(name: &str) -> String {
    let stem = Path::new(name).file_stem().unwrap_or_default().to_string_lossy();
    let base: String = slug(&stem).chars().take(32).collect();
    Some(base.trim_matches('-')).filter(|base| !base.is_empty()).unwrap_or("clip").to_owned()
}

/// Copies the seconds `from` to `to` of a file into a video.
///
/// `source`: the original. `video`: the folder of the video, which already uses the clips `used`.
/// `scripts`: the folder with the script that plays clips.
pub fn use_footage(
    footage: &Footage,
    source: &Path,
    (from, to): (f64, Option<f64>),
    (video, used): (&Path, &[Clip]),
    scripts: &Path,
    stop: &Stop,
) -> Result<Clip> {
    let base = base(&footage.name);
    fs::create_dir_all(video.join("web/clips"))?;
    let mut clip = Clip {
        clip: base.clone(),
        kind: footage.kind,
        id: footage.id.clone(),
        name: footage.name.clone(),
        credit: footage.credit.clone(),
        folder: footage.folder.clone(),
        ..Clip::default()
    };
    if footage.kind == FootageKind::Image {
        let target = clip_file(video, &base, footage.kind);
        copy_picture(source, &target, stop)?;
        (clip.width, clip.height) = probe(&target).size.unzip();
        return Ok(clip);
    }

    let end = footage.seconds.unwrap_or_default();
    let from = from.max(0.0);
    let to = to.filter(|to| *to > 0.0).map_or(end, |to| to.min(end));
    let seconds = to - from;
    if seconds.is_nan() || seconds < SHORTEST {
        return Err(Error::EmptyPart(end));
    }
    if seconds > LONGEST {
        return Err(Error::LongPart);
    }
    let earlier = used.iter().filter(|other| other.kind == footage.kind);
    let earlier = earlier.filter(|other| other.clip.rsplit_once('-').is_some_and(|(start, _)| start == base)).count();
    clip.clip = format!("{base}-{}", earlier + 1);
    let has_sound = footage.sound.unwrap_or_default();
    let hundredths = |value: f64| (value * 100.0).round_ties_even() / 100.0;
    (clip.from, clip.sound, clip.seconds) = (Some(hundredths(from)), Some(has_sound), Some(hundredths(seconds)));

    let cut = |more, target: &Path, patience| {
        let mut words = arguments!["-ss", format!("{from:.3}"), "-t", format!("{seconds:.3}"), "-i", source];
        words.extend(arguments!["-map_metadata", "-1"]);
        words.extend(more);
        words.push(target.into());
        match Run::ffmpeg(words).patience(Duration::from_secs(patience)).wait(stop) {
            Err(ProgramError::Stopped) => Err(Error::Program(ProgramError::Stopped)),
            // the check below says it
            _ => Ok(()),
        }
    };
    if footage.kind == FootageKind::Video {
        let shape = format!(
            "scale='if(gt(iw,ih),-2,min(1080,iw))':'if(gt(iw,ih),min(1080,ih),-2)':{},fps=30,format=yuv420p,setsar=1,{COPY_TAGS}",
            colour_options(source)
        );
        let mut words = arguments!["-map", "0:v:0", "-an", "-vf", shape, "-c:v", "libx264", "-preset", "veryfast"];
        words.extend(arguments!["-crf", "18", "-g", "15", "-movflags", "+faststart"]);
        words.extend(COPY_COLOURS.map(Into::into));
        cut(words, &clip_file(video, &clip.clip, footage.kind), 300)?;
    }
    if has_sound {
        fs::create_dir_all(video.join("build"))?;
        let words = arguments!["-map", "0:a:0", "-ac", "2", "-ar", "48000"];
        cut(words, &clip_file(video, &clip.clip, FootageKind::Audio), 120)?;
    }
    let file = clip_file(video, &clip.clip, footage.kind);
    if !fs::metadata(&file).is_ok_and(|about| about.len() >= 1000) {
        return Err(Error::NotCut);
    }
    if footage.kind == FootageKind::Video {
        (clip.width, clip.height) = probe(&file).size.unzip();
        let folder = video.join("web/kit");
        fs::create_dir_all(&folder)?;
        fs::copy(scripts.join(PLAYER), folder.join(PLAYER))?;
    }
    Ok(clip)
}

pub(crate) fn copy_picture(source: &Path, target: &Path, stop: &Stop) -> Result<()> {
    let size = "scale='min(2160,iw)':'min(2160,ih)':force_original_aspect_ratio=decrease";
    let mut words = arguments!["-i", source, "-frames:v", "1", "-vf", size, "-map_metadata", "-1"];
    words.extend(arguments!["-q:v", "2", "-update", "1", target]);
    match Run::ffmpeg(words).wait(stop) {
        Ok(_) => return Ok(()),
        Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
        Err(_) => {}
    }
    // HEIC pictures: macOS can read them when ffmpeg cannot
    let words = arguments!["-s", "format", "jpeg", "-Z", "2160", source, "--out", target];
    match Run::new("sips", words).wait(stop) {
        Err(ProgramError::Stopped) => Err(ProgramError::Stopped.into()),
        done => done.map(drop).map_err(|_| Error::DamagedPicture),
    }
}

/// Copies a picture that has clear parts, with them. Without any there is no copy.
pub(crate) fn copy_clear(source: &Path, target: &Path, stop: &Stop) -> Result<()> {
    let kind = source.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !matches!(kind.as_str(), "png" | "webp") {
        return Ok(());
    }
    let shape = "scale='min(2160,iw)':'min(2160,ih)':force_original_aspect_ratio=decrease,format=rgba";
    let words = arguments!["-i", source, "-frames:v", "1", "-vf", shape, "-map_metadata", "-1", "-update", "1", target];
    match Run::ffmpeg(words).wait(stop) {
        Err(ProgramError::Stopped) => return Err(ProgramError::Stopped.into()),
        // the other copy is there, so it can still be used
        Err(_) => return Ok(()),
        Ok(_) => {}
    }
    let is_clear = image::open(target).is_ok_and(|picture| picture.to_rgba8().pixels().any(|pixel| pixel[3] < 250));
    if !is_clear {
        fs::remove_file(target)?;
    }
    Ok(())
}

/// Writes one picture with twelve moments of a file and their times, so that an agent sees what is in it.
pub fn contact_sheet(
    footage: &Footage,
    source: &Path,
    (from, to): (f64, Option<f64>),
    target: &Path,
    stop: &Stop,
) -> Result<()> {
    let end = footage.seconds.unwrap_or_default();
    let from = from.min(end - 0.1).max(0.0);
    let to = to.filter(|to| *to > 0.0).map_or(end, |to| to.min(end));
    let times: Vec<f64> = (0..MOMENTS).map(|i| from + (to - from) * (i as f64 + 0.5) / MOMENTS as f64).collect();
    let folder = tempfile::tempdir()?;
    let picture = |i: usize| folder.path().join(format!("{i:02}.jpg"));
    let shape = "scale=360:360:force_original_aspect_ratio=decrease,pad=360:400:(ow-iw)/2:0:black";
    for row in (0..MOMENTS).collect::<Vec<_>>().chunks(IN_A_ROW) {
        thread::scope(|threads| {
            for i in row {
                let mut words = arguments!["-ss", format!("{:.2}", times[*i]), "-i", source, "-frames:v", "1"];
                words.extend(arguments!["-vf", shape, "-update", "1", picture(*i)]);
                // a moment that cannot be read stays black
                threads.spawn(|| Run::ffmpeg(words).patience(Duration::from_secs(60)).wait(stop));
            }
        });
        stop.check()?;
    }
    let mut sheet = RgbImage::new(CELL.0 * IN_A_ROW as u32, CELL.1 * MOMENTS.div_ceil(IN_A_ROW) as u32);
    for (i, time) in times.iter().enumerate() {
        let (x, y) = ((i % IN_A_ROW) as u32 * CELL.0, (i / IN_A_ROW) as u32 * CELL.1);
        if let Ok(picture) = image::open(picture(i)) {
            imageops::replace(&mut sheet, &picture.to_rgb8(), x.into(), y.into());
        }
        digits::write(&mut sheet, &format!("{time:.1} s"), (x + 10, y + 369), 3);
    }
    let mut file = Vec::new();
    sheet.write_with_encoder(JpegEncoder::new_with_quality(&mut file, 85)).map_err(io::Error::other)?;
    Ok(fs::write(target, file)?)
}

/// The small pictures of many files on one sheet, numbered from 1. A file without a picture gets an empty cell.
pub fn file_sheet(pictures: &[PathBuf], target: &Path) -> Result<()> {
    const SIDE: u32 = 240;
    const NUMBER: u32 = 34;
    const IN_A_ROW: u32 = 8;
    let count = pictures.len() as u32;
    let mut sheet = RgbImage::new(SIDE * IN_A_ROW.min(count.max(1)), (SIDE + NUMBER) * count.div_ceil(IN_A_ROW).max(1));
    for (i, picture) in (0..).zip(pictures) {
        let (x, y) = (i % IN_A_ROW * SIDE, i / IN_A_ROW * (SIDE + NUMBER));
        if let Ok(picture) = image::open(picture) {
            let picture = picture.thumbnail(SIDE - 8, SIDE - 8).to_rgb8();
            let left = x + (SIDE - picture.width()) / 2;
            imageops::replace(&mut sheet, &picture, left.into(), (y + NUMBER).into());
        }
        digits::write(&mut sheet, &(i + 1).to_string(), (x + 8, y + 8), 3);
    }
    let mut file = Vec::new();
    sheet.write_with_encoder(JpegEncoder::new_with_quality(&mut file, 85)).map_err(io::Error::other)?;
    Ok(fs::write(target, file)?)
}

fn video_clips<'a>(clips: &'a [Clip], video: &'a Path) -> impl Iterator<Item = (&'a Clip, std::path::PathBuf)> {
    let folder = video.join("web/clips");
    clips.iter().filter(|clip| clip.kind == FootageKind::Video).map(move |clip| (clip, folder.join(&clip.clip)))
}

/// Before export: every frame of every clip as a picture, so the recording never depends on a video player.
pub fn draw_frames(clips: &[Clip], video: &Path, stop: &Stop) -> Result<()> {
    for (clip, folder) in video_clips(clips, video) {
        let source = clip_file(video, &clip.clip, clip.kind);
        if source.is_file() {
            remove_folder(&folder)?;
            fs::create_dir_all(&folder)?;
            let words = arguments!["-i", source, "-q:v", "3", folder.join("%05d.jpg")];
            Run::ffmpeg(words).patience(Duration::from_secs(300)).wait(stop)?;
        }
    }
    Ok(())
}

/// Removes what [`draw_frames`] made.
pub fn remove_frames(clips: &[Clip], video: &Path) -> io::Result<()> {
    video_clips(clips, video).try_for_each(|(_, folder)| remove_folder(&folder))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Desk {
        folder: tempfile::TempDir,
        stop: Stop,
    }

    impl Desk {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            fs::write(folder.path().join(PLAYER), "player").unwrap();
            Self { folder, stop: Stop::default() }
        }

        /// Makes a file for the library with `ffmpeg`.
        fn file(&self, name: &str, words: &str) -> (Footage, PathBuf) {
            let source = self.folder.path().join(name);
            let words = words.split(' ').map(Into::into).chain([source.clone().into()]).collect();
            Run::ffmpeg(words).wait(&self.stop).unwrap();
            let kind = FootageKind::of(name).unwrap();
            let about = probe(&source);
            let timed = kind != FootageKind::Image;
            let footage = Footage {
                id: "f-1".into(),
                name: name.into(),
                kind,
                scope: "all".into(),
                file: name.into(),
                size: 1,
                added: 0.0,
                credit: "Me".into(),
                source: String::new(),
                folder: String::new(),
                seconds: timed.then_some(about.seconds),
                sound: timed.then_some(about.has_sound),
                width: about.size.map(|(width, _)| width),
                height: about.size.map(|(_, height)| height),
                taken: None,
            };
            (footage, source)
        }

        fn take(
            &self,
            (footage, source): &(Footage, PathBuf),
            part: (f64, Option<f64>),
            used: &[Clip],
        ) -> Result<Clip> {
            let video = self.folder.path().join("v");
            use_footage(footage, source, part, (&video, used), self.folder.path(), &self.stop)
        }
    }

    #[test]
    fn a_part_of_a_video_gets_its_own_picture_and_sound() {
        let desk = Desk::new();
        let video = desk.folder.path().join("v");
        let file = desk.file(
            "Con mèo.mov",
            "-f lavfi -i testsrc=s=2560x1440:r=30:d=3 -f lavfi -i sine=d=3 -c:v libx264 -preset ultrafast -c:a aac",
        );
        let clip = desk.take(&file, (1.0, Some(2.5)), &[]).unwrap();
        let expected = Clip {
            clip: "con-meo-1".into(),
            kind: FootageKind::Video,
            id: "f-1".into(),
            name: "Con mèo.mov".into(),
            credit: "Me".into(),
            folder: String::new(),
            from: Some(1.0),
            sound: Some(true),
            seconds: Some(1.5),
            width: Some(1920),
            height: Some(1080),
        };
        assert_eq!(clip, expected);
        assert_eq!(probe(&video.join("web/clips/con-meo-1.mp4")).seconds, 1.5);
        assert!(!probe(&video.join("web/clips/con-meo-1.mp4")).has_sound);
        assert_eq!(probe(&video.join("build/clip-con-meo-1.wav")).seconds, 1.5);
        assert_eq!(fs::read(video.join("web/kit").join(PLAYER)).unwrap(), b"player");

        // the next part has its own name, and may not be empty or too long
        let next = desk.take(&file, (2.0, None), std::slice::from_ref(&clip)).unwrap();
        assert_eq!((next.clip.as_str(), next.seconds), ("con-meo-2", Some(1.0)));
        assert_eq!(
            desk.take(&file, (2.9, None), &[]).unwrap_err().to_string(),
            "that part is empty: the file is 3.0 seconds long"
        );
        let long = (Footage { seconds: Some(500.0), ..file.0.clone() }, file.1.clone());
        assert!(matches!(desk.take(&long, (0.0, None), &[]), Err(Error::LongPart)));
        assert!(matches!(desk.take(&long, (100.0, Some(110.0)), std::slice::from_ref(&clip)), Err(Error::NotCut)));

        draw_frames(std::slice::from_ref(&clip), &video, &desk.stop).unwrap();
        assert_eq!(fs::read_dir(video.join("web/clips/con-meo-1")).unwrap().count(), 45);
        remove_frames(&[clip], &video).unwrap();
        assert!(!video.join("web/clips/con-meo-1").exists());

        let sheet = desk.folder.path().join("footage.jpg");
        contact_sheet(&file.0, &file.1, (0.0, None), &sheet, &desk.stop).unwrap();
        let sheet = image::open(sheet).unwrap().to_rgb8();
        assert_eq!(sheet.dimensions(), (1440, 1200));
        assert!((0..12).all(|i| is_filled(&sheet, i % 4 * 360, i / 4 * 400)));
    }

    /// Whether there is a picture and a time in the cell of a sheet that starts here.
    fn is_filled(sheet: &RgbImage, left: u32, top: u32) -> bool {
        let is_bright = |rows: std::ops::Range<u32>| {
            rows.flat_map(|y| (0..CELL.0).map(move |x| (x, y))).any(|(x, y)| sheet[(left + x, top + y)][0] > 200)
        };
        is_bright(80..280) && is_bright(366..392)
    }

    #[test]
    fn pictures_and_sounds_are_copied_too() {
        let desk = Desk::new();
        let picture = desk.take(&desk.file("a.png", "-f lavfi -i testsrc=s=3000x1000 -frames:v 1"), (0.0, None), &[]);
        let picture = picture.unwrap();
        assert_eq!((picture.clip.as_str(), picture.width, picture.height), ("a", Some(2160), Some(720)));
        assert_eq!((picture.seconds, picture.sound), (None, None));
        let sound = desk.take(&desk.file("b.wav", "-f lavfi -i sine=d=2"), (0.0, Some(60.0)), &[]).unwrap();
        assert_eq!((sound.clip.as_str(), sound.seconds, sound.width), ("b-1", Some(2.0), None));
        assert!(!desk.folder.path().join("v/web/kit").exists());

        let broken = desk.folder.path().join("c.jpg");
        fs::write(&broken, "no picture").unwrap();
        let (footage, _) = desk.file("d.jpg", "-f lavfi -i testsrc=s=64x64 -frames:v 1");
        assert!(matches!(desk.take(&(footage, broken), (0.0, None), &[]), Err(Error::DamagedPicture)));
    }
}
