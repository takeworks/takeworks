//! Compares with recorded pictures: what the first version of this tool, written in Python, made of the same speech.
//! It tests timing through the drawings, because the parts of a clip are private.

use std::{fs, path::Path};

use serde::Deserialize;
use takeworks_clips::{Clip, ClipPlan, Fonts, HEIGHT, Mask, Painter, Picture, Scene, Style, WIDTH, Word, mistakes};

#[derive(Deserialize)]
struct Fixture {
    words: Vec<(f64, f64, String)>,
    seen: Scene,
    clips: Vec<Expected>,
    wrong: Vec<Wrong>,
}

#[derive(Deserialize)]
struct Expected {
    plan: ClipPlan,
    duration: f64,
    frames: Vec<Frame>,
}

#[derive(Deserialize)]
struct Frame {
    style: String,
    at: f64,
    source: f64,
    file: String,
}

#[derive(Deserialize)]
struct Wrong {
    plan: serde_json::Value,
    notes: Vec<String>,
}

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

fn fixture() -> (Fixture, Vec<Word>) {
    let fixture: Fixture = serde_json::from_slice(&fs::read(fixtures().join("clips.json")).unwrap()).unwrap();
    let words = fixture.words.iter().map(|(start, end, text)| Word { start: *start, end: *end, text: text.clone() });
    let words = words.collect();
    (fixture, words)
}

#[test]
fn the_same_plans_are_refused() {
    let (fixture, words) = fixture();
    for Wrong { plan, notes } in fixture.wrong {
        // a kind that does not exist cannot even be read
        let Ok(plan) = serde_json::from_value::<ClipPlan>(plan) else { continue };
        assert_eq!(mistakes(&plan, &words).len(), notes.len(), "{notes:?}: {:?}", mistakes(&plan, &words));
    }
}

#[test]
fn every_style_looks_the_same() {
    let (fixture, words) = fixture();
    let fonts = Fonts::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/page")).unwrap();
    let (width, height) = (1280, 720);
    let mut photo = Vec::new();
    for y in 0..height {
        for x in 0..width {
            photo.extend([x * 255 / width, y * 255 / height, (x / 80 + y / 80) % 2 * 120 + 60, 255].map(|v| v as u8));
        }
    }
    let picture = Picture { width, height, pixels: &photo };
    let inside = |x: f64, y: f64| ((x - 95.0) / 35.0).powi(2) + ((y - 105.0) / 75.0).powi(2) <= 1.0;
    let shares = (0..136).flat_map(|y| (0..240).map(move |x| if inside(x.into(), y.into()) { 255 } else { 0 }));
    let mask = Mask { width: 240, height: 136, shares: shares.collect() };
    let seen = std::env::var_os("KEEP_DRAWINGS").map(std::path::PathBuf::from);
    let mut far = Vec::new();
    for expected in &fixture.clips {
        let clip = Clip::new(&expected.plan, &words, &fixture.seen, &fonts).unwrap();
        assert!((clip.duration() - expected.duration).abs() < 1e-9);
        let mut painter = Painter::new(&clip, &fonts);
        for frame in &expected.frames {
            let style = Style::named(&frame.style).unwrap();
            let drawn = painter.draw(style, picture, (frame.at, frame.source), Some(&mask)).unwrap();
            let drawn = image::RgbaImage::from_raw(WIDTH, HEIGHT, drawn).unwrap();
            if let Some(folder) = &seen {
                image::DynamicImage::from(drawn.clone()).to_rgb8().save(folder.join(&frame.file)).unwrap();
            }
            let python = image::open(fixtures().join("frames").join(&frame.file)).unwrap().to_rgb8();
            // the saved pictures are a fifth of the size, and their colours half as fine again
            let (across, down) = (python.width() / 2, python.height() / 2);
            let (mut sum, mut large) = (0.0, 0);
            for (x, y) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
                let mut worst = 0.0_f64;
                for channel in 0..3 {
                    let ours = (0..100).map(|n| drawn.get_pixel(x * 10 + n % 10, y * 10 + n / 10)[channel]);
                    let theirs = (0..4).map(|n| python.get_pixel(x * 2 + n % 2, y * 2 + n / 2)[channel]);
                    let ours = ours.map(f64::from).sum::<f64>() / 100.0;
                    worst = worst.max((ours - theirs.map(f64::from).sum::<f64>() / 4.0).abs());
                }
                sum += worst;
                large += usize::from(worst > 50.0);
            }
            let share = 1.0 / f64::from(across * down);
            let (mean, large) = (sum * share, large as f64 * share * 100.0);
            println!("{:28} {mean:6.2} {large:6.2}%", frame.file);
            // letters stand a little closer than in Python, which did not use the spacing of the fonts
            if mean > 6.0 || large > 2.2 {
                far.push(frame.file.clone());
            }
        }
    }
    assert!(far.is_empty(), "{far:?}");
}
