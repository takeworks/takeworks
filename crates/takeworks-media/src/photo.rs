//! Photos the user gives a video: checked, made smaller, and without what the camera wrote in them,
//! such as where they were taken.

use std::{fs, io::Cursor, path::Path, time::Duration};

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, codecs::jpeg::JpegEncoder, imageops::FilterType};
use serde::{Deserialize, Serialize};
use takeworks_library::slug;
use takeworks_programs::{Run, Stop, arguments};

use crate::{Error, Result};

/// The largest photo file.
pub const MAX_PHOTO_BYTES: usize = 30_000_000;
const MAX_PHOTOS: usize = 20;
/// The longest side a photo keeps, in pixels.
const LONGEST_SIDE: u32 = 2160;
const SMALLEST_SIDE: u32 = 16;
/// A small file can hold a picture that fills the memory.
const MAX_PIXELS: u64 = 240_000_000;

/// A photo in the folder of a video's page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Photo {
    /// Its path from the page, such as `pictures/my-cat.jpg`.
    #[serde(rename = "f")]
    pub file: String,
    /// Width in pixels.
    #[serde(rename = "w")]
    pub width: u32,
    /// Height in pixels.
    #[serde(rename = "h")]
    pub height: u32,
    /// The name of the user's file.
    pub name: String,
}

/// Adds a photo to a page. `already`: how many the video has.
pub fn add_photo(bytes: Vec<u8>, name: &str, already: usize, web: &Path, stop: &Stop) -> Result<Photo> {
    if already >= MAX_PHOTOS {
        return Err(Error::TooManyPhotos(MAX_PHOTOS));
    }
    let name: String = name.rsplit(['/', '\\']).next().unwrap_or_default().chars().take(80).collect();
    let refused = || Error::NotAPhoto(name.clone());
    let bytes = if is_heic(&bytes) { from_heic(&bytes, stop)?.ok_or_else(refused)? } else { bytes };
    let picture = open(bytes).ok_or_else(refused)?;
    if picture.width().min(picture.height()) < SMALLEST_SIDE {
        return Err(Error::SmallPhoto(name));
    }
    let is_large = picture.width().max(picture.height()) > LONGEST_SIDE;
    let picture = if is_large { picture.resize(LONGEST_SIDE, LONGEST_SIDE, FilterType::CatmullRom) } else { picture };

    let folder = web.join("pictures");
    fs::create_dir_all(&folder)?;
    let stem = Path::new(&name).file_stem().unwrap_or_default().to_string_lossy();
    let start: String = slug(&stem).chars().take(40).collect();
    let start = Some(start.trim_matches('-')).filter(|s| !s.is_empty()).unwrap_or("picture");
    let is_free = |stem: &str| ["jpg", "png"].iter().all(|end| !folder.join(format!("{stem}.{end}")).exists());
    let numbered = (2..).map(|n| format!("{start}-{n}"));
    let stem = std::iter::once(start.to_owned()).chain(numbered).find(|stem| is_free(stem)).unwrap_or_default();

    let mut file = Vec::new();
    let is_see_through = picture.color().has_alpha() && picture.to_rgba8().pixels().any(|p| p[3] < 255);
    let end = if is_see_through {
        picture.to_rgba8().write_to(&mut Cursor::new(&mut file), ImageFormat::Png).map_err(|_| refused())?;
        "png"
    } else {
        picture.to_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut file, 92)).map_err(|_| refused())?;
        "jpg"
    };
    fs::write(folder.join(format!("{stem}.{end}")), file)?;
    Ok(Photo { file: format!("pictures/{stem}.{end}"), width: picture.width(), height: picture.height(), name })
}

/// Reads a picture and turns it the way the camera was held.
fn open(bytes: Vec<u8>) -> Option<DynamicImage> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let turned = decoder.orientation().ok()?;
    let mut picture = DynamicImage::from_decoder(decoder).ok()?;
    picture.apply_orientation(turned);
    Some(picture)
}

/// Photos of an iPhone.
fn is_heic(bytes: &[u8]) -> bool {
    let kind = bytes.get(4..12).and_then(|start| start.strip_prefix(b"ftyp"));
    kind.is_some_and(|kind| [b"heic", b"heix", b"mif1", b"hevc", b"msf1"].iter().any(|known| kind == *known))
}

/// macOS can read them. `None` where nothing can.
fn from_heic(bytes: &[u8], stop: &Stop) -> Result<Option<Vec<u8>>> {
    let folder = tempfile::tempdir()?;
    let (source, target) = (folder.path().join("a.heic"), folder.path().join("a.jpg"));
    fs::write(&source, bytes)?;
    let words = arguments!["-s", "format", "jpeg", &source, "--out", &target];
    let done = Run::new("sips", words).patience(Duration::from_secs(40)).wait(stop);
    Ok(done.ok().and_then(|_| fs::read(target).ok()))
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    fn encoded(picture: impl Into<DynamicImage>, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        picture.into().write_to(&mut Cursor::new(&mut bytes), format).unwrap();
        bytes
    }

    /// Red on the left, blue on the right.
    fn two_colors(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, _| if x < width / 2 { Rgb([220, 0, 0]) } else { Rgb([0, 0, 220]) })
    }

    #[test]
    fn photos_are_turned_shrunk_and_lose_what_the_camera_wrote() {
        let web = tempfile::tempdir().unwrap();
        let plain = encoded(two_colors(3000, 1500), ImageFormat::Jpeg);
        // the camera was held on its side, and wrote a secret next to that
        let mut exif = b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0SECRET".to_vec();
        let length = u16::try_from(exif.len() + 2).unwrap().to_be_bytes();
        exif.splice(0..0, [0xff, 0xe1, length[0], length[1]]);
        let turned = [&plain[..2], &exif, &plain[2..]].concat();
        let stop = Stop::default();
        let photo = add_photo(turned, "C:\\photos/Con mèo của tôi.JPG", 0, web.path(), &stop).unwrap();
        let expected = Photo {
            file: "pictures/con-meo-cua-toi.jpg".into(),
            width: 1080,
            height: 2160,
            name: "Con mèo của tôi.JPG".into(),
        };
        assert_eq!(photo, expected);
        let written = fs::read(web.path().join(&photo.file)).unwrap();
        assert!(!written.windows(6).any(|part| part == b"SECRET"));
        let written = image::load_from_memory(&written).unwrap().to_rgb8();
        assert!(written[(500, 100)][0] > 180 && written[(500, 2000)][2] > 180);

        let again = add_photo(plain, "con meo cua toi.png", 19, web.path(), &stop).unwrap();
        assert_eq!((again.file.as_str(), again.width), ("pictures/con-meo-cua-toi-2.jpg", 2160));
    }

    #[test]
    fn only_photos_you_can_see_through_become_png() {
        let web = tempfile::tempdir().unwrap();
        let add = |alpha, name| {
            let picture = RgbaImage::from_fn(40, 20, |x, _| Rgba([9, 9, 9, if x == 3 { alpha } else { 255 }]));
            add_photo(encoded(picture, ImageFormat::Png), name, 0, web.path(), &Stop::default()).unwrap().file
        };
        assert_eq!((add(0, "a.png"), add(255, "b.png")), ("pictures/a.png".into(), "pictures/b.jpg".into()));
        for format in [ImageFormat::Gif, ImageFormat::WebP] {
            let bytes = encoded(DynamicImage::from(two_colors(30, 30)).to_rgba8(), format);
            assert!(
                add_photo(bytes, "😀", 0, web.path(), &Stop::default()).unwrap().file.starts_with("pictures/picture")
            );
        }
    }

    #[test]
    fn other_files_are_refused() {
        let web = tempfile::tempdir().unwrap();
        let add = |bytes: &[u8], already| add_photo(bytes.to_vec(), "x.jpg", already, web.path(), &Stop::default());
        let good = encoded(two_colors(40, 40), ImageFormat::Jpeg);
        assert!(matches!(add(&good, 20), Err(Error::TooManyPhotos(20))));
        assert!(matches!(add(&good[..good.len() / 8], 0), Err(Error::NotAPhoto(_))));
        assert!(matches!(add(b"\0\0\0\x18ftypheicnothing", 0), Err(Error::NotAPhoto(_))));
        assert!(matches!(add(b"<svg/>", 0), Err(Error::NotAPhoto(_))));
        assert!(matches!(add(&encoded(two_colors(15, 90), ImageFormat::Png), 0), Err(Error::SmallPhoto(_))));
        assert!(!web.path().join("pictures").exists());
    }
}
