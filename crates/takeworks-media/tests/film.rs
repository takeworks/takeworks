//! A film made of whole copies shows exactly the pictures it was asked for, in the colours of every other video.

use std::{
    fs,
    path::{Path, PathBuf},
};

use takeworks_library::FootageKind;
use takeworks_media::{Change, Copied, Dress, Film, Layer, LayerPicture, Pose, Shot, Size, Stop, Whole};
use takeworks_programs::{Run, arguments, command};

/// How bright picture `number` of the source is. Neighbours are far apart.
fn level(number: impl TryInto<u32>) -> u32 {
    let number: u32 = number.try_into().ok().unwrap();
    40 + (number * 37) % 160
}

struct Desk {
    folder: tempfile::TempDir,
    stop: Stop,
}

impl Desk {
    fn new() -> Self {
        Self { folder: tempfile::tempdir().unwrap(), stop: Stop::default() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// A film whose pictures say which one they are.
    fn film(&self, name: &str, size: &str, frames: u32, more: &str) -> PathBuf {
        // the encoder takes an odd side only when no colour is left out
        let format = if size == "321x181" { "yuv444p" } else { "yuv420p" };
        let grey = format!("color=black:s={size}:r=30,format={format},geq=lum='40+mod(N*37,160)':cb=128:cr=128{more}");
        let file = self.path(name);
        let mut words = arguments!["-f", "lavfi", "-i", grey, "-frames:v", frames.to_string()];
        words.extend(arguments!["-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", &file]);
        Run::ffmpeg(words).wait(&self.stop).unwrap();
        file
    }

    fn copy(&self, source: &Path, clip: &str, seconds: f64) -> Copied {
        let whole = Whole { source, kind: FootageKind::Video, seconds, video: self.folder.path(), clip };
        whole.copy_picture(&self.stop, |_| ()).unwrap();
        whole.finish(&self.stop).unwrap()
    }

    fn clip(&self, clip: &str) -> PathBuf {
        self.path("web/clips").join(format!("{clip}.mp4"))
    }

    /// The brightness of every picture, in the middle of it.
    fn levels(&self, file: &Path) -> Vec<u32> {
        let raw = self.path("levels.raw");
        let shape = "crop=16:16,extractplanes=y";
        Run::ffmpeg(arguments!["-i", file, "-vf", shape, "-fps_mode", "passthrough", "-f", "rawvideo", &raw])
            .wait(&self.stop)
            .unwrap();
        fs::read(raw)
            .unwrap()
            .chunks(256)
            .map(|picture| picture.iter().copied().map(u32::from).sum::<u32>() / 256)
            .collect()
    }
}

fn colours(file: &Path) -> String {
    let entries = "stream=color_space,color_transfer,color_primaries,color_range";
    let words = ["-v", "error", "-select_streams", "v:0", "-show_entries", entries, "-of", "default=nw=1:nk=1"];
    let output = command("ffprobe").args(words).arg(file).output().unwrap();
    String::from_utf8(output.stdout).unwrap().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn assert_levels(found: &[u32], expected: &[u32]) {
    assert_eq!(found.len(), expected.len());
    for (i, (found, expected)) in found.iter().zip(expected).enumerate() {
        assert!(found.abs_diff(*expected) <= 6, "picture {i} is {found} and not {expected}");
    }
}

#[test]
fn every_picture_of_a_film_is_the_right_one() {
    let desk = Desk::new();
    let source = desk.film("source.mp4", "320x180", 90, "");
    let copied = desk.copy(&source, "a", 3.0);
    assert_eq!((copied.frames, copied.size), (90, Some((320, 180))));
    assert_levels(&desk.levels(&desk.clip("a")), &(0..90).map(level).collect::<Vec<_>>());

    let shot = |from, length| Shot {
        file: desk.clip("a"),
        from,
        speed: 100,
        length,
        until: None,
        since: 0,
        change: None,
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        blurs: Vec::new(),
    };
    // the start, one that begins between two whole pictures, the shortest one, the very end, and a cut that is none
    let mut shots = vec![shot(0, 7), shot(22, 20), shot(61, 3), shot(80, 10), shot(30, 5), shot(35, 5)];
    let mut expected: Vec<u32> =
        shots.iter().flat_map(|shot| shot.from..shot.from + i64::from(shot.length)).map(level).collect();
    // one that stands still after a while, long enough for two parts
    shots.push(Shot { until: Some(45), ..shot(40, 640) });
    expected.extend((40..680).map(|picture| level(picture.min(44))));
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "23", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();
    let (target, work) = (desk.path("film.mp4"), desk.path("work"));
    let film = Film { shots: &shots, layers: &[], size: Size { width: 180, height: 320 }, work: &work };
    film.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
    assert_levels(&desk.levels(&target), &expected);
    assert_eq!(colours(&desk.clip("a")), "tv bt709 iec61966-2-1 bt709");
    assert_eq!(colours(&target), "tv bt709 bt709 bt709");
}

#[test]
fn a_film_at_another_speed_shows_the_right_pictures() {
    let desk = Desk::new();
    let source = desk.film("source.mp4", "320x180", 90, "");
    desk.copy(&source, "a", 3.0);
    let shot = |speed, from, length| Shot {
        file: desk.clip("a"),
        from,
        speed,
        length,
        until: None,
        since: 0,
        change: None,
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        blurs: Vec::new(),
    };
    // whole and from the middle, long enough for two parts, and one that goes on where another ends
    let shots = [
        shot(200, 0, 45),
        shot(25, 41, 30),
        shot(137, 5, 40),
        shot(50, 100, 20),
        shot(50, 120, 20),
        shot(400, 3, 19),
        shot(12, 0, 700),
    ];
    let expected: Vec<u32> = shots
        .iter()
        .flat_map(|shot| {
            (shot.from..shot.from + i64::from(shot.length)).map(|picture| picture * i64::from(shot.speed) / 100)
        })
        .map(level)
        .collect();
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "30", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();
    let (target, work) = (desk.path("film.mp4"), desk.path("work"));
    let size = Size { width: 180, height: 320 };
    Film { shots: &shots, layers: &[], size, work: &work }.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
    assert_levels(&desk.levels(&target), &expected);

    // the same clips over a black one, as large as the frame
    let black = desk.path("black.jpg");
    let words = arguments!["-f", "lavfi", "-i", "color=black:s=180x320", "-frames:v", "1", &black];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    let below = [Shot { file: black, length: expected.len() as u32, ..shot(100, 0, 1) }];
    let mut at = 0;
    let layers = shots.each_ref().map(|shot| {
        at += shot.length;
        let picture = LayerPicture {
            first: Some(shot.from as u32),
            speed: shot.speed,
            fills: true,
            is_clear: false,
            dress: shot.dress,
        };
        let (from, still) = (at - shot.length, Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 });
        let poses = vec![still; shot.length as usize];
        Layer {
            file: shot.file.clone(),
            x: 0,
            y: 0,
            from,
            until: at,
            size,
            poses,
            picture: Some(picture),
            blurs: Vec::new(),
        }
    });
    Film { shots: &below, layers: &layers, size, work: &work }.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
    assert_levels(&desk.levels(&target), &expected);
}

#[test]
fn a_layer_is_there_for_exactly_its_pictures() {
    let desk = Desk::new();
    let source = desk.film("source.mp4", "320x180", 90, "");
    desk.copy(&source, "a", 3.0);
    let shots = [(0, 30), (60, 10), (0, 700)].map(|(from, length)| Shot {
        file: desk.clip("a"),
        from,
        speed: 100,
        length,
        until: Some(90),
        since: 0,
        change: None,
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        blurs: Vec::new(),
    });
    let white = desk.path("white.png");
    let words = arguments!["-f", "lavfi", "-i", "color=white:s=40x40,format=rgba", "-frames:v", "1", &white];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    let layer = |x, from, until| Layer {
        file: white.clone(),
        x,
        y: 70,
        from,
        until,
        size: Size { width: 40, height: 40 },
        poses: Vec::new(),
        picture: None,
        blurs: Vec::new(),
    };
    // over a cut, over the border of two parts, and one that lies next to where the pictures are measured
    let layers = [layer(140, 25, 33), layer(140, 638, 643), layer(-20, 0, 740)];
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "25", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();
    let (target, work) = (desk.path("film.mp4"), desk.path("work"));
    let film = Film { shots: &shots, layers: &layers, size: Size { width: 320, height: 180 }, work: &work };
    film.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
    let pictures = (0..30).chain(60..70).chain((0..700).map(|picture| picture.min(89)));
    let expected = pictures
        .enumerate()
        .map(|(at, picture)| if (25..33).contains(&at) || (638..643).contains(&at) { 235 } else { level(picture) });
    assert_levels(&desk.levels(&target), &expected.collect::<Vec<_>>());
    assert_eq!(colours(&target), "tv bt709 bt709 bt709");
}

/// Where the bright part of every picture is: its middle, and how many pixels it has.
fn found(film: &Path, raw: &Path, size: Size, stop: &Stop) -> Vec<(f64, f64, f64)> {
    let words = arguments!["-i", film, "-vf", "extractplanes=y", "-fps_mode", "passthrough", "-f", "rawvideo", raw];
    Run::ffmpeg(words).wait(stop).unwrap();
    let pictures = fs::read(raw).unwrap();
    let measure = |picture: &[u8]| {
        let (mut x, mut y, mut sum) = (0.0, 0.0, 0.0);
        for (i, light) in picture.iter().enumerate() {
            let light = f64::from(light.saturating_sub(24)) / 211.0;
            x += light * (f64::from(i as u32 % size.width) + 0.5);
            y += light * (f64::from(i as u32 / size.width) + 0.5);
            sum += light;
        }
        (x / sum, y / sum, sum)
    };
    pictures.chunks((size.width * size.height) as usize).map(measure).collect()
}

#[test]
fn what_moves_is_at_its_place_in_every_picture() {
    let desk = Desk::new();
    let size = Size { width: 320, height: 180 };
    let draw = |name: &str, graph: &str| {
        let file = desk.path(name);
        Run::ffmpeg(arguments!["-f", "lavfi", "-i", graph, "-frames:v", "1", "-q:v", "1", &file])
            .wait(&desk.stop)
            .unwrap();
        file
    };
    // a white square of 40 pixels in the middle of a black photo, and the same as a layer
    let photo = draw("photo.jpg", "color=black:s=320x180,drawbox=140:70:40:40:white:fill");
    let black = draw("black.jpg", "color=black:s=320x180");
    let white = draw("white.png", "color=white:s=40x40,format=rgba");
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "22", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();

    // slowly over the border of two parts, less than a pixel with every picture, and at picture 300 it jumps
    let length = 640_u32;
    let poses: Vec<Pose> = (0..length)
        .map(|at| {
            let part = f64::from(at) / f64::from(length);
            let y = if at < 300 { 0.4 } else { 0.6 };
            Pose { x: 0.3 + 0.4 * part, y, scale: 1.0 + 0.5 * part, rotation: 90.0 * part, opacity: 1.0 }
        })
        .collect();
    let shot = |file: &Path, poses| Shot {
        file: file.into(),
        from: 0,
        speed: 100,
        length,
        until: None,
        since: 0,
        change: None,
        fills: true,
        dress: Dress::default(),
        poses,
        blurs: Vec::new(),
    };
    let layer = Layer {
        file: white,
        x: 0,
        y: 0,
        from: 0,
        until: length,
        size: Size { width: 40, height: 40 },
        poses: poses.clone(),
        picture: None,
        blurs: Vec::new(),
    };
    let film = |name: &str, shots: &[Shot], layers: &[Layer]| {
        let target = desk.path(name);
        let film = Film { shots, layers, size, work: &desk.path("work") };
        film.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
        assert_eq!(colours(&target), "tv bt709 bt709 bt709");
        found(&target, &desk.path("found.raw"), size, &desk.stop)
    };
    let moved = film("moved.mp4", &[shot(&photo, poses.clone())], &[]);
    let laid = film("laid.mp4", &[shot(&black, Vec::new())], std::slice::from_ref(&layer));
    for (name, found) in [("photo", moved), ("layer", laid)] {
        assert_eq!(found.len(), poses.len());
        for (at, ((x, y, pixels), pose)) in found.iter().zip(&poses).enumerate() {
            let off = (x - pose.x * 320.0).abs().max((y - pose.y * 180.0).abs());
            assert!(off < 0.35, "{name} {at}: {off:.2} pixels off");
            let side = (pixels.sqrt() - 40.0 * pose.scale).abs();
            assert!(side < 1.2, "{name} {at}: its side is {side:.2} pixels off");
        }
    }

    // half of it is seen, then nothing
    let seen: Vec<Pose> = (0..30)
        .map(|at| Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: [1.0, 0.5, 0.0][at / 10] })
        .collect();
    let dimmed = Shot { length: 30, ..shot(&photo, seen.clone()) };
    let layer = Layer { until: 30, poses: seen, ..layer };
    for (shots, layers) in
        [(vec![dimmed], vec![]), (vec![Shot { length: 30, ..shot(&black, Vec::new()) }], vec![layer])]
    {
        let target = desk.path("dim.mp4");
        Film { shots: &shots, layers: &layers, size, work: &desk.path("work") }
            .draw(&sound, &target, &desk.stop, &|_| ())
            .unwrap();
        let expected: Vec<u32> = [235, 126, 16].into_iter().flat_map(|level| [level; 10]).collect();
        assert_levels(&desk.levels(&target), &expected);
    }
}

#[test]
fn files_from_a_phone_become_even_steady_and_upright() {
    let desk = Desk::new();
    // pictures come at uneven times, as from a phone in the dark: 60 of them in about 2.6 seconds
    let uneven = desk.film("uneven.mkv", "320x180", 60, ",settb=1/1000,setpts='N*43+mod(N*17,13)'");
    let copied = desk.copy(&uneven, "uneven", 2.6);
    assert!((76..=79).contains(&copied.frames), "{} pictures", copied.frames);
    // one side is odd
    let odd = desk.film("odd.mkv", "321x181", 10, "");
    let (width, height) = desk.copy(&odd, "odd", 0.33).size.unwrap();
    assert_eq!((width % 2, height % 2), (0, 0));
    // held upright: the file lies on its side and says so
    let lying = desk.film("lying.mp4", "320x180", 10, "");
    let turned = desk.path("turned.mp4");
    let words = arguments!["-display_rotation", "90", "-i", lying, "-c", "copy", &turned];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    assert_eq!(desk.copy(&turned, "turned", 0.33).size, Some((180, 320)));
}

#[test]
fn hdr_becomes_the_colours_of_every_other_video() {
    let desk = Desk::new();
    let hlg = desk.path("hlg.mkv");
    // three greys in HLG: dark, middle, and a highlight above the white of a usual screen
    let bars =
        "color=black:s=300x100:r=30,format=yuv420p10le,geq=lum='if(lt(X,100),240,if(lt(X,200),480,860))':cb=512:cr=512";
    let mut words = arguments!["-f", "lavfi", "-i", bars, "-frames:v", "5", "-c:v", "libx265", "-crf", "8"];
    words.extend(arguments![
        "-x265-params",
        "log-level=none:colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc"
    ]);
    words.extend(arguments![
        "-color_trc",
        "arib-std-b67",
        "-color_primaries",
        "bt2020",
        "-colorspace",
        "bt2020nc",
        &hlg
    ]);
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    desk.copy(&hlg, "hlg", 0.17);
    assert_eq!(colours(&desk.clip("hlg")), "tv bt709 iec61966-2-1 bt709");
    let raw = desk.path("greys.raw");
    let words = arguments!["-i", desk.clip("hlg"), "-frames:v", "1", "-vf", "scale=3:1:flags=area,format=gray"];
    Run::ffmpeg([words, arguments!["-f", "rawvideo", &raw]].concat()).wait(&desk.stop).unwrap();
    let greys = fs::read(raw).unwrap();
    assert!(greys[0] + 25 < greys[1] && greys[1] + 25 < greys[2] && greys[2] < 254, "{greys:?}");
}

#[test]
fn a_clip_over_a_film_shows_the_right_picture_of_it() {
    let desk = Desk::new();
    let source = desk.film("source.mp4", "320x180", 90, "");
    desk.copy(&source, "a", 3.0);
    let size = Size { width: 320, height: 180 };
    let dress = Dress { size, ..Dress::default() };
    let shots = [(0, 30), (60, 10), (0, 600)].map(|(from, length)| Shot {
        file: desk.clip("a"),
        from,
        speed: 100,
        length,
        until: Some(90),
        since: 0,
        change: None,
        fills: true,
        dress,
        poses: Vec::new(),
        blurs: Vec::new(),
    });
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "25", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();
    let still = Pose { x: 0.5, y: 0.5, scale: 0.5, rotation: 0.0, opacity: 1.0 };
    let turned = |at: u32| Pose { rotation: 20.0, x: 0.45 + f64::from(at) * 0.001, ..still };
    // over two cuts. One that stands, one that is round, one that is turned, and one that moves
    for (dress, poses) in [
        (dress, vec![still; 60]),
        (Dress { round: 0.5, ..dress }, vec![still; 60]),
        (dress, vec![turned(0); 60]),
        (Dress { round: 0.5, ..dress }, (0..60).map(turned).collect()),
    ] {
        let layer = Layer {
            file: desk.clip("a"),
            x: 0,
            y: 0,
            from: 20,
            until: 80,
            size,
            poses,
            picture: Some(LayerPicture { speed: 100, first: Some(15), fills: false, is_clear: false, dress }),
            blurs: Vec::new(),
        };
        // the same over the border of two parts, where it holds its last picture for a moment
        let late = Layer {
            from: 620,
            until: 639,
            picture: layer.picture.map(|picture| LayerPicture { first: Some(75), ..picture }),
            ..layer.clone()
        };
        let (target, work) = (desk.path("film.mp4"), desk.path("work"));
        let film = Film { shots: &shots, layers: &[layer, late], size, work: &work };
        film.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
        let pictures = (0..30).chain(60..70).chain((0..600).map(|picture| picture.min(89)));
        let expected = pictures.zip(0..).map(|(picture, at): (u32, u32)| match at {
            20..80 => level(15 + at - 20),
            620..639 => level((75 + at - 620).min(89)),
            _ => level(picture),
        });
        assert_levels(&desk.levels(&target), &expected.collect::<Vec<_>>());
    }
}

#[test]
fn one_shot_goes_over_into_the_next() {
    let desk = Desk::new();
    let source = desk.film("source.mp4", "320x180", 90, "");
    desk.copy(&source, "a", 3.0);
    let shot = |from, length| Shot {
        file: desk.clip("a"),
        from,
        since: 0,
        speed: 100,
        length,
        until: Some(90),
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        change: None,
        blurs: Vec::new(),
    };
    let still = Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 };
    let clear = |opacity| Pose { opacity, ..still };
    let part = |i: u32| f64::from(i + 1) / 13.0;
    // the first one ends 4 pictures before the end of its file, the second one starts at the 2nd picture of it
    let change = |ways| {
        let next = shot(2, 30).piece(-6, 12);
        Shot { change: Some(Box::new(Change { next, ways })), ..shot(66, 20).piece(14, 12) }
    };
    let fade = change([vec![still; 12], (0..12).map(|i| clear(part(i))).collect()]);
    let black = change([
        (0..12).map(|i| clear((1.0 - 2.0 * part(i)).max(0.0))).collect(),
        (0..12).map(|i| clear((2.0 * part(i) - 1.0).max(0.0))).collect(),
    ]);
    // the middle of the frame shows the first one until more than half of the second one is there
    let slide =
        change([0, 1].map(|side| (0..12).map(|i| Pose { x: 0.5 + f64::from(side) - part(i), ..still }).collect()));
    let shots = [shot(66, 14), fade, shot(8, 24), black, slide];
    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "4", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();
    let (target, work) = (desk.path("film.mp4"), desk.path("work"));
    let size = Size { width: 180, height: 320 };
    Film { shots: &shots, layers: &[], size, work: &work }.draw(&sound, &target, &desk.stop, &|_| ()).unwrap();
    let first = |i: u32| f64::from(level((80 + i).min(89)));
    let second = |i: u32| f64::from(level((i + 2).saturating_sub(6)));
    let mixed = |i: u32, a: f64, b: f64| ((first(i) - 16.0) * a * (1.0 - b) + (second(i) - 16.0) * b + 16.0) as u32;
    let mut expected: Vec<u32> = (66..80).map(level).collect();
    expected.extend((0..12).map(|i| mixed(i, 1.0, part(i))));
    expected.extend((8..32).map(level));
    expected.extend((0..12).map(|i| mixed(i, (1.0 - 2.0 * part(i)).max(0.0), (2.0 * part(i) - 1.0).max(0.0))));
    expected.extend((0..12).map(|i| if i < 6 { first(i) } else { second(i) } as u32));
    assert_levels(&desk.levels(&target), &expected);

    // a single picture of it, as the agent looks at it
    let photo = desk.path("photo.jpg");
    shots[1].piece(8, 1).draw_first(size, (&[], 0), &photo, &desk.stop).unwrap();
    let seen = desk.levels(&photo)[0];
    // a JPEG goes from 0 to 255
    let wanted = (mixed(8, 1.0, part(8)) - 16) * 255 / 219;
    assert!(seen.abs_diff(wanted) <= 6, "{seen} and not {wanted}");
}

#[test]
fn part_cache_reuses_unchanged_parts_and_busts_on_edits_or_input_changes() {
    let desk = Desk::new();
    let source_a = desk.film("source-a.mp4", "320x180", 45, "");
    let source_b = desk.film("source-b.mp4", "320x180", 45, "");
    desk.copy(&source_a, "a", 1.5);
    desk.copy(&source_b, "b", 1.5);

    let sound = desk.path("sound.wav");
    let silence = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "3", &sound];
    Run::ffmpeg(silence).wait(&desk.stop).unwrap();

    let white = desk.path("white.png");
    Run::ffmpeg(arguments!["-f", "lavfi", "-i", "color=white:s=40x40,format=rgba", "-frames:v", "1", &white])
        .wait(&desk.stop)
        .unwrap();

    let shot = |clip: &str| Shot {
        file: desk.clip(clip),
        from: 0,
        since: 0,
        speed: 100,
        length: 45,
        until: None,
        fills: true,
        dress: Dress::default(),
        poses: Vec::new(),
        change: None,
        blurs: Vec::new(),
    };
    let shots = [shot("a"), shot("b")];
    let size = Size { width: 320, height: 180 };
    let cache = desk.path("part-cache");
    let work = desk.path("work");
    let target = desk.path("out.mp4");

    // (a) First render misses both parts; second identical render hits both parts.
    let first = Film { shots: &shots, layers: &[], size, work: &work }
        .draw_cached(&sound, &target, &cache, &desk.stop, &|_| ())
        .unwrap();
    assert_eq!((first.total_parts, first.cached_parts, first.rendered_parts), (2, 0, 2));
    let baseline_levels = desk.levels(&target);

    let second = Film { shots: &shots, layers: &[], size, work: &work }
        .draw_cached(&sound, &target, &cache, &desk.stop, &|_| ())
        .unwrap();
    assert_eq!((second.total_parts, second.cached_parts, second.rendered_parts), (2, 2, 0));
    assert_levels(&desk.levels(&target), &baseline_levels);

    // (b) Adding a layer only over the second part re-renders only part 2 and reuses part 1.
    let overlay = Layer {
        file: white,
        x: 140,
        y: 70,
        from: 50,
        until: 65,
        size: Size { width: 40, height: 40 },
        poses: Vec::new(),
        picture: None,
        blurs: Vec::new(),
    };
    let edited = Film { shots: &shots, layers: &[overlay], size, work: &work }
        .draw_cached(&sound, &target, &cache, &desk.stop, &|_| ())
        .unwrap();
    assert_eq!((edited.total_parts, edited.cached_parts, edited.rendered_parts), (2, 1, 1));
    let edited_levels = desk.levels(&target);
    assert!(edited_levels[55] > 220, "overlay appears on part 2: {}", edited_levels[55]);
    assert_levels(&edited_levels[..45], &baseline_levels[..45]);

    // (c) Modifying input clip `a` busts part 1 cache cleanly while still reusing part 2.
    let bright_a = desk.path("bright-a.mp4");
    let words = arguments![
        "-f",
        "lavfi",
        "-i",
        "color=white:s=320x180:r=30,format=yuv420p",
        "-frames:v",
        "45",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-crf",
        "12",
        &bright_a
    ];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    fs::copy(&bright_a, desk.clip("a")).unwrap();

    let busted = Film { shots: &shots, layers: &[], size, work: &work }
        .draw_cached(&sound, &target, &cache, &desk.stop, &|_| ())
        .unwrap();
    assert_eq!((busted.total_parts, busted.cached_parts, busted.rendered_parts), (2, 1, 1));
    let busted_levels = desk.levels(&target);
    assert!(busted_levels[10] > 220, "modified clip a must be re-rendered: {}", busted_levels[10]);
    assert_levels(&busted_levels[45..], &baseline_levels[45..]);
}
