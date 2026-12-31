use serde::Deserialize;

use super::*;

#[derive(Deserialize)]
struct Cases {
    shots: Vec<Case>,
}

/// An invented shot, and what the old Python did with it.
#[derive(Deserialize)]
struct Case {
    faces: Value,
    text: Value,
    pictures: Vec<Drawn>,
    frame: (u32, u32),
    filters: Vec<String>,
    between: (f64, f64),
    read: Vec<f64>,
}

/// A small picture: a color with boxes on it.
#[derive(Deserialize)]
struct Drawn {
    behind: [u8; 3],
    boxes: Vec<(usize, usize, usize, usize, [u8; 3])>,
}

impl Drawn {
    fn pixels(&self) -> Vec<[u8; 3]> {
        let mut pixels = vec![self.behind; THUMBNAIL.0 * THUMBNAIL.1];
        for (x, y, width, height, color) in &self.boxes {
            for row in *y..y + height {
                pixels[row * THUMBNAIL.0..][*x..x + width].fill(*color);
            }
        }
        pixels
    }
}

#[test]
fn shots_are_framed_like_before() {
    let cases: Cases = serde_json::from_str(include_str!("../../tests/fixtures/cases.json")).unwrap();
    for (i, case) in cases.shots.iter().enumerate() {
        let (faces, text) = (looks(&case.faces), looks(&case.text));
        let (faces, words): (Vec<&Look>, Vec<&Look>) = (faces.iter().collect(), text.iter().collect());
        let pixels: Vec<_> = case.pictures.iter().map(Drawn::pixels).collect();
        let pictures: Vec<_> = pixels.iter().map(|pixels| Thumbnail { pixels, width: THUMBNAIL.0 }).collect();
        let frame = Size { width: case.frame.0, height: case.frame.1 };
        let shape = f64::from(frame.width) / f64::from(frame.height);
        let drawing = shot::drawing(&pictures, WIDE);
        let keep = Sides::join(shot::big_text(&words, WIDE), drawing);
        let layout = shot::layout(shot::people(&faces, shape, WIDE), &faces, keep, shape, WIDE);
        let color = drawing.map(|_| shot::background(&pictures));
        assert_eq!(shot::filters(7, "trim", &layout, frame, color.as_deref()), case.filters, "shot {i}");
        assert_eq!(shot::worth_reading(case.between, &text), case.read, "shot {i}");
    }
}

#[test]
fn very_short_shots_join_the_one_before() {
    assert_eq!(runs(vec![40, 0, 5, 47, 95], 100), [(0, 40), (40, 100)]);
    assert_eq!(runs(Vec::new(), 30), [(0, 30)]);
}

/// The color in the middle of the picture at a second of a video.
fn color(video: &Path, at: &str) -> [u8; 3] {
    let words = arguments!["-ss", at, "-i", video, "-frames:v", "1", "-vf", "crop=20:20,scale=1:1", "-f", "rawvideo"];
    let printed = Run::ffmpeg([words, arguments!["-pix_fmt", "rgb24", "-"]].concat()).wait(&Stop::default()).unwrap();
    printed.output[..3].try_into().unwrap()
}

#[test]
fn a_wide_cut_becomes_a_tall_video() {
    let folder = tempfile::tempdir().unwrap();
    let (wide, target) = (folder.path().join("wide.mp4"), folder.path().join("target.mp4"));
    // two shots: red in the middle, then a blue box on white, far to the left
    let picture = "color=red:s=1920x1080:r=30:d=1[a];color=white:s=1920x1080:r=30:d=1,drawbox=150:300:500:400:blue:fill[b];[a][b]concat[v]";
    let words = arguments!["-filter_complex", picture, "-map", "[v]", "-pix_fmt", "yuv420p", &wide];
    let stop = Stop::default();
    Run::ffmpeg(words).wait(&stop).unwrap();
    let job = Reframe {
        wide,
        duration: 2.0,
        joins: vec![0],
        target: target.clone(),
        frame: Size { width: 1080, height: 1920 },
        finder: None,
    };
    let said = std::cell::RefCell::new(Vec::new());
    let segments = reframe(&job, &stop, &|line| said.borrow_mut().push(line.to_owned())).unwrap();
    assert_eq!(segments, [(0, 30, 1), (30, 60, 1)]);
    assert_eq!(*said.borrow(), ["Finding faces to reframe the shot", "Reframing around the speaker"]);
    let about = takeworks_library::probe(&target);
    assert_eq!((about.size, about.seconds), (Some((1080, 1920)), 2.0));
    let ([red, _, _], [_, _, blue]) = (color(&target, "0.5"), color(&target, "1.5"));
    assert!(red > 200 && blue > 200, "the box on the left was moved into the picture");
    assert!(color(&target, "1.5")[0] < 60);

    stop.stop();
    assert!(matches!(reframe(&job, &stop, &|_| ()), Err(crate::Error::Program(ProgramError::Stopped))));
}

#[test]
fn a_frame_follows_somebody_who_moves() {
    let crop = shot::Crop { x: 900, y: 0, width: 606, height: 1080 };
    let looks = |x: &dyn Fn(f64) -> f64| -> Vec<Look> {
        (0..16)
            .map(|n| f64::from(n) / 4.0)
            .map(|t| Look { at: 5.0 + t, found: vec![[x(t), 200.0, 200.0, 200.0]] })
            .collect()
    };
    let way = |looks: &[Look]| shot::follow(&looks.iter().collect::<Vec<_>>(), crop, 5.0, WIDE);
    assert_eq!(way(&looks(&|t| 1100.0 + 40.0 * t.sin())), [], "a small movement");
    let mut once = looks(&|_| 1103.0);
    once[7].found[0][0] = 300.0;
    assert!(way(&once).iter().all(|(_, x)| (x - 900.0).abs() < 5.0), "one wrong reading");

    let moved = looks(&|t| if t < 2.0 { 1100.0 } else { 1500.0 });
    let path = way(&moved);
    assert!((path[0].1 - 897.0).abs() < 30.0 && (path[path.len() - 1].1 - 1297.0).abs() < 30.0, "{path:?}");
    assert!(path.len() < 8 && path.is_sorted_by(|a, b| a.0 < b.0 && a.1 <= b.1 + 1.0), "{path:?}");
    let two: Vec<Look> = moved
        .iter()
        .map(|look| Look { found: [look.found.clone(), vec![[400.0, 200.0, 200.0, 200.0]]].concat(), ..*look })
        .collect();
    assert_eq!(way(&two), [], "two people share the frame");
    let filter = shot::moving(0, "null", crop, &path, Size { width: 1080, height: 1920 });
    assert!(filter.contains("crop=1080:1920:'") && filter.contains("*max(t-"), "{filter}");
}

#[test]
fn split_screen_shot_has_no_black_box_and_keeps_captions_at_bottom() {
    // Two 16:9 panels side-by-side in 1920x1080 (y = 270..810), surrounded by black bars
    // above and below and separated by a vertical black seam in the middle.
    let drawn =
        Drawn { behind: [0, 0, 0], boxes: vec![(0, 27, 94, 54, [180, 90, 60]), (98, 27, 94, 54, [60, 120, 200])] };
    let pixels = drawn.pixels();
    let thumbs = [Thumbnail { pixels: &pixels, width: THUMBNAIL.0 }];
    let frame = Size { width: 1080, height: 1920 };
    let shape = f64::from(frame.width) / f64::from(frame.height);
    // One face in each split-screen panel; left face is larger (primary speaker).
    let look = Look { at: 0.5, found: vec![[320.0, 380.0, 190.0, 190.0], [1320.0, 410.0, 140.0, 140.0]] };
    let faces = [&look];
    let crops = shot::people(&faces, shape, WIDE);
    assert_eq!(crops.len(), 2, "raw face layout stacks two panels");
    let raw = shot::layout(crops, &faces, None, shape, WIDE);
    let clean = shot::avoid_split_black(raw, &faces, &thumbs, shape, WIDE);
    let shot::Layout::Fill(parts) = clean else { panic!("expected Fill layout, got {clean:?}") };
    assert_eq!(parts.len(), 1, "split-screen resolves to one panel so captions stay at bottom");
    let crop = parts[0];
    assert!(crop.y >= 268 && crop.y + crop.height <= 812, "crop avoids top/bottom black bars: {crop:?}");
    assert!(crop.x + crop.width <= 944, "crop stays inside the left panel without crossing seam: {crop:?}");
    // Dark letterboxed scene without faces is not padded as a drawing on black.
    assert!(shot::drawing(&thumbs, WIDE).is_none());
}
