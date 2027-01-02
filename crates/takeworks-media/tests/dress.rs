//! What is done to a picture itself: every part of it is where it belongs, in the right colour.

use std::{fs, path::PathBuf};

use takeworks_library::FootageKind;
use takeworks_media::{Backdrop, Dress, Film, Layer, LayerPicture, Pose, Shot, Size, Stop, Whole};
use takeworks_programs::{Run, arguments};

const FRAME: Size = Size { width: 180, height: 320 };
/// The four parts of the photo: at the top left and right, then at the bottom.
const PARTS: [[u8; 3]; 4] = [[200, 60, 50], [70, 160, 80], [60, 80, 190], [190, 170, 60]];
const BACK: [u8; 3] = [120, 40, 140];

struct Desk {
    folder: tempfile::TempDir,
    stop: Stop,
}

impl Desk {
    /// With a photo of 400 to 200 pixels.
    fn new() -> Self {
        let desk = Self { folder: tempfile::tempdir().unwrap(), stop: Stop::default() };
        let boxes = PARTS.iter().enumerate().map(|(i, [red, green, blue])| {
            format!("drawbox={}:{}:200:100:0x{red:02x}{green:02x}{blue:02x}:fill", i % 2 * 200, i / 2 * 100)
        });
        let graph = format!("color=black:s=400x200,format=rgb24,{}", boxes.collect::<Vec<_>>().join(","));
        let words = arguments!["-f", "lavfi", "-i", graph, "-frames:v", "1", "-q:v", "1", desk.path("photo.jpg")];
        Run::ffmpeg(words).wait(&desk.stop).unwrap();
        let sound = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "1", desk.path("sound.wav")];
        Run::ffmpeg(sound).wait(&desk.stop).unwrap();
        desk
    }

    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// The colours at these places of the film, from 0 to 1 in the frame.
    fn seen(&self, fills: bool, dress: Dress, pose: Option<Pose>, places: &[(f64, f64)]) -> Vec<[u8; 3]> {
        self.seen_under(&[], (fills, dress, pose), places)
    }

    /// The same with these layers over it.
    fn seen_under(
        &self,
        layers: &[Layer],
        (fills, dress, pose): (bool, Dress, Option<Pose>),
        places: &[(f64, f64)],
    ) -> Vec<[u8; 3]> {
        let poses = pose.map_or_else(Vec::new, |pose| vec![pose; 4]);
        let dress = Dress { size: Size { width: 400, height: 200 }, ..dress };
        let shots = [Shot {
            file: self.path("photo.jpg"),
            from: 0,
            speed: 100,
            length: 4,
            until: None,
            since: 0,
            change: None,
            fills,
            dress,
            poses,
            blurs: Vec::new(),
        }];
        let (target, raw) = (self.path("film.mp4"), self.path("film.raw"));
        let film = Film { shots: &shots, layers, size: FRAME, work: &self.path("work") };
        film.draw(&self.path("sound.wav"), &target, &self.stop, &|_| ()).unwrap();
        let shape = "select=eq(n\\,3),scale=in_color_matrix=bt709:in_range=tv:flags=accurate_rnd+full_chroma_int+full_chroma_inp,format=rgb24";
        Run::ffmpeg(arguments!["-i", target, "-vf", shape, "-frames:v", "1", "-f", "rawvideo", &raw])
            .wait(&self.stop)
            .unwrap();
        let picture = fs::read(raw).unwrap();
        let at = |(x, y): &(f64, f64)| {
            let place = |part: f64, side: u32| ((part * f64::from(side)) as usize).min(side as usize - 1);
            let first = (place(*y, FRAME.height) * FRAME.width as usize + place(*x, FRAME.width)) * 3;
            [picture[first], picture[first + 1], picture[first + 2]]
        };
        places.iter().map(at).collect()
    }
}

#[track_caller]
fn assert_colours(found: &[[u8; 3]], expected: &[[u8; 3]]) {
    let is_near = |(a, b): (&[u8; 3], &[u8; 3])| a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) <= 6);
    assert!(found.len() == expected.len() && found.iter().zip(expected).all(is_near), "{found:?}, not {expected:?}");
}

const CORNERS: [(f64, f64); 4] = [(0.2, 0.2), (0.8, 0.2), (0.2, 0.8), (0.8, 0.8)];

#[test]
fn a_picture_is_cut_and_mirrored() {
    let desk = Desk::new();
    let [red, green, blue, yellow] = PARTS;
    assert_colours(&desk.seen(true, Dress::default(), None, &CORNERS), &PARTS);
    let mirror = |x, y| Dress { mirror: (x, y), ..Dress::default() };
    assert_colours(&desk.seen(true, mirror(true, false), None, &CORNERS), &[green, red, yellow, blue]);
    assert_colours(&desk.seen(true, mirror(false, true), None, &CORNERS), &[blue, yellow, red, green]);
    // only the part at the top right is left, and it is cut before it is mirrored
    let dress = Dress { crop: [0.5, 0.0, 0.0, 0.5], ..mirror(true, true) };
    assert_colours(&desk.seen(true, dress, None, &CORNERS), &[green; 4]);
}

#[test]
fn what_lies_behind_is_seen_where_the_picture_does_not_reach() {
    let desk = Desk::new();
    let [red, green, ..] = PARTS;
    let colour = Dress { behind: Backdrop::Color(BACK), ..Dress::default() };
    // all of the photo is seen: 180 to 90 pixels in the middle
    let places = [(0.5, 0.1), (0.2, 0.42), (0.8, 0.42), (0.5, 0.9), (0.02, 0.33), (0.02, 0.39)];
    assert_colours(&desk.seen(false, colour, None, &places), &[BACK, red, green, BACK, BACK, red]);
    let black = Dress::default();
    assert_colours(&desk.seen(false, black, None, &places[..2]), &[[0; 3], red]);
    // half as large, and the half that is cut off makes room too
    let small = Pose { x: 0.25, y: 0.25, scale: 0.5, rotation: 0.0, opacity: 1.0 };
    let places = [(0.25, 0.08), (0.25, 0.18), (0.6, 0.25), (0.25, 0.42)];
    let cut = Dress { crop: [0.0, 0.0, 0.5, 0.0], ..colour };
    assert_colours(&desk.seen(false, cut, Some(small), &places), &[BACK, red, BACK, BACK]);
    // half clear, the colour behind shines through
    let half = Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 0.5 };
    let mixed = std::array::from_fn(|i| u8::midpoint(red[i], BACK[i]));
    assert_colours(&desk.seen(true, colour, Some(half), &CORNERS[..1]), &[mixed]);
    // blurred: far from every edge it is still the colour of that part
    let blur = Dress { behind: Backdrop::Blur, ..Dress::default() };
    let [_, _, blue, yellow] = PARTS;
    let found = desk.seen(false, blur, None, &[(0.1, 0.05), (0.9, 0.05), (0.1, 0.95), (0.9, 0.95), (0.2, 0.42)]);
    assert_colours(&found, &[red, green, blue, yellow, red]);
}

#[test]
fn corners_are_as_round_as_asked() {
    let desk = Desk::new();
    let [red, ..] = PARTS;
    let round = Dress { round: 1.0, behind: Backdrop::Color(BACK), ..Dress::default() };
    // a circle of 90 pixels around the corner: up to 26 pixels from both sides are outside of it
    let at = |pixels: f64| (pixels / 180.0, pixels / 320.0);
    assert_colours(&desk.seen(true, round, None, &[at(3.0), at(23.0), at(42.0)]), &[BACK, BACK, red]);
    let black = Dress { behind: Backdrop::Color([0; 3]), ..round };
    assert_colours(&desk.seen(true, black, None, &[at(3.0), at(42.0)]), &[[0; 3], red]);
    // it moves along with the picture
    let small = Pose { x: 0.5, y: 0.5, scale: 0.5, rotation: 90.0, opacity: 1.0 };
    let [_, _, blue, _] = PARTS;
    let places = [(0.02, 0.5), (0.26, 0.5), (0.4, 0.4), (0.5, 0.2)];
    let found = desk.seen(true, round, Some(small), &places);
    assert_colours(&[found[0], found[2], found[3]], &[BACK, blue, BACK]);
}

#[test]
fn colours_are_mixed_as_the_window_does() {
    let desk = Desk::new();
    // more than 2, less than 0, and something added
    let colours = [[2.4, -0.6, -0.2, -0.1], [-0.2, 1.3, 0.1, 0.05], [0.0, 0.3, 0.5, 0.2]];
    let expected = PARTS.map(|part| {
        std::array::from_fn(|to| {
            let [red, green, blue, more]: [f64; 4] = colours[to];
            let mixed = red * f64::from(part[0]) + green * f64::from(part[1]) + blue * f64::from(part[2]);
            (mixed + more * 255.0).round().clamp(0.0, 255.0) as u8
        })
    });
    let dress = Dress { colours: Some(colours), ..Dress::default() };
    assert_colours(&desk.seen(true, dress, None, &CORNERS), &expected);
    // the bars around it are not part of the picture
    assert_colours(&desk.seen(false, dress, None, &[(0.5, 0.1)]), &[[0; 3]]);
}

const STILL: Pose = Pose { x: 0.5, y: 0.5, scale: 1.0, rotation: 0.0, opacity: 1.0 };

/// A photo of 200 to 200 pixels: red at the left, nothing at the right but the white it was drawn on.
fn sticker(desk: &Desk, name: &str) -> PathBuf {
    let color = |x: u32| if x < 100 { [0xc8, 0x3c, 0x32, 255] } else { [255, 255, 255, 0] };
    image::RgbaImage::from_fn(200, 200, |x, _| image::Rgba(color(x))).save(desk.path(name)).unwrap();
    desk.path(name)
}

#[test]
fn the_copy_of_a_photo_keeps_its_clear_parts() {
    let desk = Desk::new();
    let copy = |source: PathBuf, clip: &str| {
        let whole = Whole { source: &source, kind: FootageKind::Image, seconds: 0.0, video: desk.folder.path(), clip };
        whole.copy_picture(&desk.stop, |_| ()).unwrap();
        let copied = whole.finish(&desk.stop).unwrap();
        assert_eq!(desk.path(&format!("web/clips/{clip}.png")).is_file(), copied.is_clear);
        copied.is_clear
    };
    assert!(copy(sticker(&desk, "a.png"), "a"));
    assert!(copy(sticker(&desk, "b.webp"), "b"));
    let full = arguments!["-i", desk.path("photo.jpg"), desk.path("full.png")];
    Run::ffmpeg(full).wait(&desk.stop).unwrap();
    assert!(!copy(desk.path("full.png"), "c") && !copy(desk.path("photo.jpg"), "d"));
}

#[test]
fn a_photo_lies_over_the_film_with_its_clear_parts() {
    let desk = Desk::new();
    let [red, green, ..] = PARTS;
    let file = sticker(&desk, "sticker.png");
    let size = Size { width: 200, height: 200 };
    let layer = |poses: Vec<Pose>, dress: Dress, is_clear: bool| Layer {
        file: if is_clear { file.clone() } else { desk.path("photo.jpg") },
        x: 0,
        y: 0,
        from: 1,
        until: 4,
        size,
        poses,
        picture: Some(LayerPicture {
            speed: 100,
            first: None,
            fills: false,
            is_clear,
            dress: Dress { size: if is_clear { size } else { Size { width: 400, height: 200 } }, ..dress },
        }),
        blurs: Vec::new(),
    };
    let seen = |layers: &[Layer], places: &[(f64, f64)]| {
        let under = Dress { crop: [0.5, 0.0, 0.0, 0.5], ..Dress::default() };
        desk.seen_under(layers, (true, under, None), places)
    };
    // 90 to 90 pixels in the middle, over a film that is green all over
    let half = Pose { scale: 0.5, ..STILL };
    let places = [(0.3, 0.5), (0.48, 0.5), (0.53, 0.5), (0.7, 0.5), (0.5, 0.2)];
    let wanted = [red, red, green, green, green];
    let still = layer(vec![half; 3], Dress::default(), true);
    assert_colours(&seen(std::slice::from_ref(&still), &places), &wanted);
    // one that moves gets there on its last picture
    let from = |x: f64| Pose { x, ..half };
    let moving = layer(vec![from(0.3), from(0.4), from(0.5)], Dress::default(), true);
    assert_colours(&seen(&[moving], &places), &wanted);
    // other colours and round corners leave what is clear as it is. Red becomes blue here
    let colours = Some([[0.0, 0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]]);
    let dress = Dress { colours, round: 1.0, ..Dress::default() };
    let blue = [red[2], red[1], red[0]];
    let places = [(0.3, 0.5), (0.7, 0.5), (0.27, 0.38)];
    assert_colours(&seen(&[layer(vec![half; 3], dress, true)], &places), &[blue, green, green]);
    // the last one lies on top, half clear here, and a photo without clear parts can be round too
    let top = layer(vec![Pose { opacity: 0.5, ..half }; 3], Dress { round: 1.0, ..Dress::default() }, false);
    let found = seen(&[still, top], &[(0.35, 0.48), (0.28, 0.445)]);
    assert_colours(&found, &[red, red]);
    let found =
        seen(&[layer(vec![half; 3], Dress { round: 1.0, ..Dress::default() }, false)], &[(0.35, 0.48), (0.28, 0.445)]);
    assert_colours(&found, &[red, green]);
}

#[test]
fn a_picture_that_covers_the_frame_is_where_it_was_and_sharper() {
    let desk = Desk::new();
    // 400 to 200 in 180 to 320: all of it is 180 to 90, and it covers the frame at 3.56
    let pose = Pose { x: 0.9, y: 0.45, scale: 4.2, rotation: 0.0, opacity: 1.0 };
    let covers = Dress { covers: true, ..Dress::default() };
    let places = [(0.1, 0.1), (0.98, 0.1), (0.1, 0.9), (0.98, 0.9), (0.5, 0.3), (0.5, 0.6)];
    let usual = desk.seen(false, Dress::default(), Some(pose), &places);
    assert_colours(&desk.seen(false, covers, Some(pose), &places), &usual);

    // thin lines: they are still there, and were nearly gone before
    let lines = "nullsrc=s=400x200,geq=lum='if(lt(mod(X,4),2),235,16)':cb=128:cr=128";
    let words = arguments!["-y", "-f", "lavfi", "-i", lines, "-frames:v", "1", "-q:v", "1", desk.path("photo.jpg")];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    let row: Vec<(f64, f64)> = (20..160).map(|x| ((f64::from(x) + 0.5) / 180.0, 0.5)).collect();
    let spread = |dress| {
        let seen = desk.seen(false, dress, Some(pose), &row);
        let bright = seen.iter().map(|colour| colour[1]);
        bright.clone().max().unwrap() - bright.min().unwrap()
    };
    let (sharp, soft) = (spread(covers), spread(Dress::default()));
    assert!(sharp > 150 && u32::from(sharp) > 2 * u32::from(soft), "{sharp} and {soft}");
}

#[test]
fn a_picture_that_never_rests_can_be_drawn() {
    let desk = Desk::new();
    let place = |i: u32, by: u32| 0.5 + 0.4 * f64::from(i * by % 97) / 97.0;
    let poses: Vec<Pose> = (0..600)
        .map(|i| Pose { x: place(i, 31), y: place(i, 57), scale: 4.0 + place(i, 13), rotation: 0.0, opacity: 1.0 })
        .collect();
    let dress = Dress { size: Size { width: 400, height: 200 }, covers: true, ..Dress::default() };
    let file = desk.path("photo.jpg");
    let shots = [Shot {
        file,
        from: 0,
        speed: 100,
        length: 600,
        until: None,
        since: 0,
        change: None,
        fills: false,
        dress,
        poses,
        blurs: Vec::new(),
    }];
    let film = Film { shots: &shots, layers: &[], size: FRAME, work: &desk.path("work") };
    let words = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "20", desk.path("long.wav")];
    Run::ffmpeg(words).wait(&desk.stop).unwrap();
    film.draw(&desk.path("long.wav"), &desk.path("long.mp4"), &desk.stop, &|_| ()).unwrap();
}
