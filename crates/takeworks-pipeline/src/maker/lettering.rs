//! What lies over the picture: words, objects and photos. The preview, the finished file and the photos for an agent all use the picture made here.

use std::{
    borrow::Cow,
    collections::HashMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    sync::{Arc, OnceLock},
};

use serde_json::{Value, json};
use takeworks_media::{BlurBox, Layer, LayerPicture, Size};
use takeworks_text::{Drawn, Fonts, LINE, draw_shape};
use takeworks_timeline::{
    CaptionLook, Color, Copy, Figure, Filter, Fit, Font, Kind, Placed, Shape, Style, Text, Timeline, Writing,
};
use takeworks_video::Frame;

use super::{
    Maker,
    hand_export::{dress, poses},
};
use crate::{Desk, Result};

/// Where the pictures lie, in the folder of a video.
const PICTURES: &str = "build/words";

impl Desk {
    /// The fonts for words on the picture. They are read once.
    fn lettering(&self) -> Result<Arc<Fonts>> {
        static FONTS: OnceLock<Arc<Fonts>> = OnceLock::new();
        if let Some(fonts) = FONTS.get() {
            return Ok(fonts.clone());
        }
        let fonts = Arc::new(Fonts::read(&self.places.assets.join("page"))?);
        Ok(FONTS.get_or_init(|| fonts).clone())
    }

    /// What can be chosen for words on the picture.
    pub fn text_choices(&self) -> Value {
        let fonts = Font::ALL
            .map(|font| json!({"font": font, "name": font.name(), "file": font.file(), "weight": font.weight()}));
        let styles = Style::ALL.map(|style| json!({"style": style, "text": style.text("")}));
        let captions = CaptionLook::ALL.map(|look| {
            let (at_once, light) = look.pace();
            json!({"look": look, "text": look.text(""), "at_once": at_once, "light": light})
        });
        let filters = Filter::ALL.map(|filter| json!({"filter": filter, "tone": filter.tone()}));
        let figures = Figure::ALL.map(Shape::new);
        json!({"figures": figures, "fonts": fonts, "styles": styles, "captions": captions, "line": LINE, "filters": filters})
    }
}

impl Maker {
    /// The picture of a text, as it lies on this video.
    pub fn draw_text(&self, text: &Text) -> Result<Drawn> {
        let frame = self.production.read(|video| video.frame());
        Ok(self.desk.lettering()?.draw(text, (frame.width, frame.height))?)
    }

    /// The same for a caption. `light`: a word with another colour.
    pub fn draw_caption(&self, text: &Text, light: Option<(usize, Color)>) -> Result<Drawn> {
        let frame = self.production.read(|video| video.frame());
        Ok(self.desk.lettering()?.draw_caption(text, light, (frame.width, frame.height))?)
    }

    /// The characters of this text no font has.
    pub(super) fn letters_missing(&self, words: &str) -> Result<String> {
        Ok(self.desk.lettering()?.missing(words))
    }

    /// Everything that lies over the main track, the one on top last. `at`: only what is there at this picture.
    pub(super) fn layers_on(&self, timeline: &Timeline, frame: Frame, at: Option<u32>) -> Result<Vec<Layer>> {
        self.layers_with_blurs(timeline, frame, at, &HashMap::new())
    }

    /// The layers over the picture, with the face blur boxes found for the clip or photo layers that ask for them.
    pub(super) fn layers_with_blurs(
        &self,
        timeline: &Timeline,
        frame: Frame,
        at: Option<u32>,
        blurs: &HashMap<String, Vec<BlurBox>>,
    ) -> Result<Vec<Layer>> {
        let folder = self.production.folder().join(PICTURES);
        let is_there = |start: u32, end: u32| at.is_none_or(|at| start <= at && at < end);
        let mut layers = Vec::new();
        for part in timeline.layers().into_iter().filter(|part| is_there(part.start, part.end())) {
            if let Some(text) = &part.item.text {
                let writing = Writing {
                    item: part.item,
                    text: Cow::Borrowed(text),
                    light: None,
                    start: part.start,
                    end: part.end(),
                };
                layers.push(self.word_layer(&writing, frame, &folder)?);
            } else if let Some(shape) = &part.item.shape {
                let pixels = draw_shape(shape, part.item.round, (frame.width, frame.height))?;
                layers.push(still_layer(&Drawn { pixels, missing: String::new() }, &part, frame, &folder)?);
            } else if matches!(part.media.kind, Kind::Image | Kind::Video) && part.media.copy == Copy::Ready {
                layers.push(self.picture_layer(&part, blurs.get(&part.item.id).cloned().unwrap_or_default()));
            }
        }
        let captions = timeline.writings();
        let captions = captions.iter().filter(|w| w.item.caption.is_some() && is_there(w.start, w.end));
        for writing in captions {
            layers.push(self.word_layer(writing, frame, &folder)?);
        }
        Ok(layers)
    }

    fn picture_layer(&self, part: &Placed, blurs: Vec<BlurBox>) -> Layer {
        let (is_clear, is_film) = (part.media.clear, part.media.kind == Kind::Video);
        let kind = if is_film {
            "mp4"
        } else if is_clear {
            "png"
        } else {
            "jpg"
        };
        let name = format!("web/clips/{}.{kind}", part.media.clip);
        Layer {
            file: self.production.folder().join(name),
            x: 0,
            y: 0,
            from: part.start,
            until: part.end(),
            size: Size { width: part.media.width, height: part.media.height },
            poses: every_pose(part),
            picture: Some(LayerPicture {
                first: is_film.then_some(part.item.from),
                speed: part.item.speed.percent(),
                fills: part.item.fit == Fit::Fill,
                is_clear,
                dress: dress(part),
            }),
            blurs,
        }
    }

    /// What is written, as pictures that lie over a film.
    #[cfg(test)]
    pub(super) fn words_on(&self, writings: &[Writing], frame: Frame) -> Result<Vec<Layer>> {
        let folder = self.production.folder().join(PICTURES);
        writings.iter().map(|writing| self.word_layer(writing, frame, &folder)).collect()
    }

    fn word_layer(&self, writing: &Writing, frame: Frame, folder: &Path) -> Result<Layer> {
        let (fonts, size) = (self.desk.lettering()?, (frame.width, frame.height));
        let drawn = if writing.item.caption.is_some() {
            fonts.draw_caption(&writing.text, writing.light, size)?
        } else {
            fonts.draw(&writing.text, size)?
        };
        let placed = Placed { item: writing.item, media: &takeworks_timeline::Media::default(), start: writing.start };
        let layer = still_layer(&drawn, &placed, frame, folder)?;
        Ok(Layer { until: writing.end, poses: poses(writing.poses()), ..layer })
    }
}

/// Where a layer is at each of its pictures, also when it stands still.
fn every_pose(part: &Placed) -> Vec<takeworks_media::Pose> {
    let all = poses(part.poses());
    if all.is_empty() {
        let own = poses(vec![part.item.pose(part.media, 0)]);
        return own.into_iter().cycle().take(part.item.length as usize).collect();
    }
    all
}

/// A picture that was drawn, as a layer for the time of its item.
fn still_layer(drawn: &Drawn, part: &Placed, frame: Frame, folder: &Path) -> Result<Layer> {
    let (width, height) = (drawn.pixels.width(), drawn.pixels.height());
    let mut hasher = DefaultHasher::new();
    (width, height, drawn.pixels.data()).hash(&mut hasher);
    // the name says what is in it, so two that are drawn at once never disturb each other
    let file = folder.join(format!("{:016x}.png", hasher.finish()));
    if !file.is_file() {
        fs::create_dir_all(folder)?;
        let half = folder.join(format!("{}.half", uuid::Uuid::new_v4()));
        fs::write(&half, drawn.png()?)?;
        fs::rename(half, &file)?;
    }
    Ok(Layer {
        file,
        x: corner_of(part.item.x, frame.width, width),
        y: corner_of(part.item.y, frame.height, height),
        from: part.start,
        until: part.end(),
        size: Size { width, height },
        poses: poses(part.poses()),
        picture: None,
        blurs: Vec::new(),
    })
}

/// Where a picture starts whose middle is at a place of the frame: always an even pixel, because a film keeps colours
/// for two pixels together. The interface counts the same way.
fn corner_of(place: f64, side: u32, size: u32) -> i32 {
    ((place * f64::from(side) - f64::from(size) / 2.0) / 2.0).round() as i32 * 2
}

#[cfg(test)]
mod tests {
    use takeworks_media::{Dress, Film, Shot};
    use takeworks_programs::{Run, Stop, arguments};
    use takeworks_timeline::{Command, Item, Media, Timeline, Word};
    use takeworks_video::Video;

    use super::*;
    use crate::testing;

    /// What a window shows and what the finished file has are the same picture.
    #[test]
    fn the_file_shows_the_words_the_preview_shows() {
        let home = tempfile::tempdir().unwrap();
        let desk = Arc::new(testing::desk(home.path()));
        testing::add_fonts(home.path());
        let production = desk.productions.add(Video { id: "v-words".into(), ..Video::default() });
        let maker = desk.maker(production);

        let mut timeline = Timeline::default();
        for (i, style) in Style::ALL.iter().enumerate() {
            let y = 0.1 + i as f64 * 0.15;
            let command = json!({"do": "add_text", "words": "Buổi sáng ở Huế", "style": style, "x": 0.4731, "y": y});
            timeline.apply(&[serde_json::from_value::<Command>(command).unwrap()], None).unwrap();
        }
        // and a caption with the word that is being said in another colour
        let media = Media { clip: "talk".into(), frames: 30, ..Media::default() };
        let media = timeline.add_media(media);
        timeline
            .apply(
                &[Command::Add { media: media.clone(), track: None, index: None, start: 0, row: None, new_row: false }],
                None,
            )
            .unwrap();
        let word = |text: &str, start| Word { text: text.into(), start, end: start + 10 };
        let (words, look) = ([word("Nước", 0), word("đá", 10), word("nổi", 20)], CaptionLook::Spoken);
        timeline
            .caption(&media, vec![Item { x: 0.6, y: 0.95, ..Item::of_words(&words, 30, &look.text(""), look.pace()) }]);

        let writings = timeline.writings_at(0);
        assert!(writings.len() == Style::ALL.len() + 1 && writings[Style::ALL.len()].light.is_some());
        let frame = maker.production.read(|video| video.frame());
        let layers = maker.words_on(&writings, frame).unwrap();

        // in the window: the picture of every text with its middle at its place, over a grey film
        let grey = 0x60;
        let (width, height) = (frame.width as i32, frame.height as i32);
        let mut seen = vec![[f64::from(grey); 3]; (width * height) as usize];
        for part in &writings {
            let is_caption = part.item.caption.is_some();
            let drawn =
                if is_caption { maker.draw_caption(&part.text, part.light) } else { maker.draw_text(&part.text) };
            let drawn = drawn.unwrap();
            let wide = drawn.pixels.width() as i32;
            let left = corner_of(part.item.x, frame.width, drawn.pixels.width());
            let top = corner_of(part.item.y, frame.height, drawn.pixels.height());
            for (i, pixel) in drawn.pixels.pixels().iter().enumerate() {
                let (x, y) = (left + i as i32 % wide, top + i as i32 / wide);
                if (0..width).contains(&x) && (0..height).contains(&y) {
                    let under = 1.0 - f64::from(pixel.alpha()) / 255.0;
                    let over = [pixel.red(), pixel.green(), pixel.blue()].map(f64::from);
                    let place = &mut seen[(y * width + x) as usize];
                    *place = std::array::from_fn(|c| over[c] + place[c] * under);
                }
            }
        }

        // in the file
        let at = |name: &str| home.path().join(name);
        let stop = Stop::default();
        let color = format!("color=0x606060:s={width}x{height}:r=30,format=rgb24");
        let still = arguments!["-f", "lavfi", "-i", color, "-frames:v", "1", "-q:v", "1", at("grey.jpg")];
        Run::ffmpeg(still).wait(&stop).unwrap();
        let sound = arguments!["-f", "lavfi", "-i", "anullsrc=r=48000:cl=stereo", "-t", "1", at("sound.wav")];
        Run::ffmpeg(sound).wait(&stop).unwrap();
        let shots = [Shot {
            file: at("grey.jpg"),
            from: 0,
            speed: 100,
            length: 3,
            until: None,
            since: 0,
            change: None,
            fills: true,
            dress: Dress::default(),
            poses: Vec::new(),
            blurs: Vec::new(),
        }];
        let size = Size { width: frame.width, height: frame.height };
        let film = Film { shots: &shots, layers: &layers, size, work: &at("work") };
        film.draw(&at("sound.wav"), &at("film.mp4"), &stop, &|_| ()).unwrap();
        let back = "extractplanes=y";
        let raw = arguments!["-i", at("film.mp4"), "-frames:v", "1", "-vf", back, "-f", "rawvideo", at("film.raw")];
        Run::ffmpeg(raw).wait(&stop).unwrap();
        let film = fs::read(at("film.raw")).unwrap();
        assert_eq!(film.len(), seen.len());

        // how bright a colour is in a film
        let light =
            |[red, green, blue]: [f64; 3]| 16.0 + (0.2126 * red + 0.7152 * green + 0.0722 * blue) * 219.0 / 255.0;
        let off = film.iter().zip(&seen).map(|(found, seen)| (f64::from(*found) - light(*seen)).abs());
        let off: Vec<f64> = off.collect();
        let average = off.iter().sum::<f64>() / off.len() as f64;
        let far = off.iter().filter(|off| **off > 40.0).count();
        // the encoder softens edges a little. A text one pixel away gives more than ten times as many
        assert!(average < 1.0 && far < off.len() / 5000, "{average:.2} off on average, {far} pixels far off");
    }
}
