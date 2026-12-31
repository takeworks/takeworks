//! Downloads satellite pictures of places and packs them for the globe of a video page.
//!
//! The pictures are EOxCloudless 2016 (CC BY 4.0), which has to be credited on screen.

use std::{
    collections::BTreeSet,
    fs,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use futures_util::{StreamExt, TryStreamExt, stream};
use image::{DynamicImage, codecs::jpeg::JpegEncoder};
use reqwest::header::USER_AGENT;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use takeworks_video::json::spaced;

use crate::{
    Error, Place, Result,
    globe::{EARTH, notes},
};

const NAME: &str = "TakeWorks/0.1 (video maps)";
const PICTURES: &str = "https://tiles.maps.eox.at/wms?service=WMS&version=1.1.1&request=GetMap&layers=s2cloudless_3857&styles=&srs=EPSG:3857&format=image/jpeg";
/// Half the width of the world in web map metres.
const HALF_WORLD: f64 = 20_037_508.342_789_244;
/// Width of the world in the units the globe uses.
const GLOBE_WORLD: f64 = 65536.0;
/// Pixels along one side of a tile.
const TILE: u32 = 256;
/// Up to this zoom level a picture shows a whole region.
const WIDE: i32 = 8;
const AT_ONCE: usize = 3;
const QUALITY: u8 = 84;
/// Pieces and lists that belong to a pack.
const PIECES: &str = "pieces.json";
const NOTES: &str = "places.md";
/// Their names in packs from before the names were English.
const OLD_PIECES: &str = "manh.json";
const OLD_NOTES: &str = "noi.md";

/// Downloads a file from one of the map services.
pub(crate) async fn fetch(url: &str) -> Result<Vec<u8>> {
    let client = reqwest::Client::builder().timeout(Duration::from_secs(60)).build()?;
    let once = async || -> reqwest::Result<Vec<u8>> {
        let answer = client.get(url).header(USER_AGENT, NAME).send().await?.error_for_status()?;
        Ok(answer.bytes().await?.to_vec())
    };
    for wait in [500, 1000, 2000] {
        if let Ok(found) = once().await {
            return Ok(found);
        }
        tokio::time::sleep(Duration::from_millis(wait)).await;
    }
    Ok(once().await?)
}

/// One picture: a zoom level, its top left tile, and how many tiles it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Piece {
    zoom: i32,
    left: i64,
    top: i64,
    across: u32,
    down: u32,
}

impl Piece {
    /// The piece around a point. Wide views sit on a coarse grid, so nearby places share a picture.
    pub(crate) fn around(place: &Place, zoom: i32, (across, down): (u32, u32)) -> Self {
        let tiles = 2_f64.powi(zoom);
        let lat = place.lat.clamp(-84.0, 84.0).to_radians();
        let y = (1.0 - lat.tan().asinh() / std::f64::consts::PI) / 2.0 * tiles;
        let x = (place.lon + 180.0) / 360.0 * tiles;
        let step = if zoom <= WIDE { 3.0 } else { 1.0 };
        let on_grid =
            |middle: f64, size: u32| (((middle - f64::from(size) / 2.0) / step).round_ties_even() * step) as i64;
        let lowest = tiles as i64 - i64::from(down);
        Self { zoom, left: on_grid(x, across), top: on_grid(y, down).min(lowest).max(0), across, down }
    }

    fn name(self) -> String {
        let Self { zoom, left, top, across, down } = self;
        format!("{zoom}-{left}-{top}-{across}x{down}")
    }

    /// One request for the whole piece. The free service drops people who ask for hundreds of tiles.
    pub(crate) fn address(self) -> String {
        let tile = 2.0 * HALF_WORLD / 2_f64.powi(self.zoom);
        let (left, top) = (self.left as f64, self.top as f64);
        let (right, bottom) = (left + f64::from(self.across), top + f64::from(self.down));
        let west_south = format!("{:.3},{:.3}", left * tile - HALF_WORLD, HALF_WORLD - bottom * tile);
        let east_north = format!("{:.3},{:.3}", right * tile - HALF_WORLD, HALF_WORLD - top * tile);
        let (width, height) = (self.across * TILE, self.down * TILE);
        format!("{PICTURES}&width={width}&height={height}&bbox={west_south},{east_north}")
    }

    /// Where it goes on the globe.
    pub(crate) fn entry(self) -> Value {
        let unit = GLOBE_WORLD / 2_f64.powi(self.zoom);
        json!({
            "name": self.name(), "x": self.left as f64 * unit, "y": self.top as f64 * unit,
            "w": f64::from(self.across) * unit, "h": f64::from(self.down) * unit, "soft": 0.16,
        })
    }
}

/// Deserts and ice are burnt out in the wide views, and white words vanish on them.
fn calm(picture: DynamicImage) -> DynamicImage {
    const BRIGHT: u8 = 170;
    let mut picture = picture.into_rgb8();
    for value in picture.iter_mut().filter(|value| **value > BRIGHT) {
        *value = BRIGHT + (f64::from(*value - BRIGHT) * 0.5).round_ties_even() as u8;
    }
    picture.into()
}

/// The service sometimes answers with PNG although JPEG was asked for, so the content decides.
fn repack(picture: &[u8], is_wide: bool) -> image::ImageResult<Vec<u8>> {
    let picture = image::load_from_memory(picture)?;
    let picture = if is_wide { calm(picture) } else { picture.into_rgb8().into() };
    let mut packed = Vec::new();
    picture.write_with_encoder(JpegEncoder::new_with_quality(&mut packed, QUALITY))?;
    Ok(packed)
}

/// Writes a file in one go, so a stopped download never leaves half of one.
fn save(file: &Path, content: &[u8]) -> Result<()> {
    let folder = file.parent().ok_or_else(|| Error::internal("a file without a folder"))?;
    fs::create_dir_all(folder)?;
    let mut new = tempfile::NamedTempFile::new_in(folder)?;
    std::io::Write::write_all(&mut new, content)?;
    new.persist(file).map_err(|e| Error::internal(e.error))?;
    Ok(())
}

/// Every satellite picture on this computer.
#[derive(Debug, Clone)]
pub struct Imagery {
    folder: PathBuf,
    toolkit: PathBuf,
}

impl Imagery {
    /// `folder` keeps what is downloaded. `toolkit` has the globe's script, its guide and the packs
    /// that ship with the app.
    pub fn new(folder: impl Into<PathBuf>, toolkit: impl Into<PathBuf>) -> Self {
        Self { folder: folder.into(), toolkit: toolkit.into() }
    }

    async fn piece(&self, piece: Piece) -> Result<PathBuf> {
        let file = self.folder.join("pieces").join(format!("{}.jpg", piece.name()));
        if !file.exists() {
            let picture = fetch(&piece.address()).await?;
            let target = file.clone();
            let work = move || save(&target, &repack(&picture, piece.zoom <= WIDE).map_err(Error::internal)?);
            tokio::task::spawn_blocking(work).await.map_err(Error::internal)??;
        }
        Ok(file)
    }

    /// Downloads every picture these places need in a frame of this size. Returns the name of the pack.
    pub async fn prepare(&self, places: &[Place], (width, height): (u32, u32)) -> Result<String> {
        let tiles = match height.cmp(&width) {
            std::cmp::Ordering::Greater => (6, 10),
            std::cmp::Ordering::Less => (10, 6),
            std::cmp::Ordering::Equal => (8, 8),
        };
        let key = format!("{:x}", Sha256::digest(spaced(&json!([places, tiles.0, tiles.1]))));
        let key = key[..16].to_owned();
        let folder = self.folder.join(&key);
        if !folder.join(PIECES).exists() {
            // wide first: the globe draws them in this order
            let around = |place| Place::levels(place).into_iter().map(move |zoom| Piece::around(place, zoom, tiles));
            let pieces: BTreeSet<Piece> = places.iter().flat_map(around).collect();
            let work: Vec<_> = pieces.iter().map(|piece| self.piece(*piece)).collect();
            let files: Vec<PathBuf> = stream::iter(work).buffered(AT_ONCE).try_collect().await?;
            fs::create_dir_all(&folder)?;
            for file in &files {
                fs::copy(file, folder.join(file.file_name().unwrap_or_default()))?;
            }
            let list: Vec<Value> = pieces.into_iter().map(Piece::entry).collect();
            save(&folder.join(PIECES), spaced(&list).as_bytes())?;
        }
        let across = EARTH * 2.0 * 20_f64.to_radians().tan() * f64::from(width) / f64::from(height);
        save(&folder.join(NOTES), notes(places, across).as_bytes())?;
        Ok(key)
    }

    /// A pack by name: one made here, else one that ships with the app.
    pub fn pack(&self, name: &str) -> Option<Globe<'_>> {
        let is_name = Path::new(name).components().count() == 1
            && matches!(Path::new(name).components().next(), Some(Component::Normal(_)));
        let folders = [self.folder.join(name), self.toolkit.join("places").join(name)];
        let folder = folders
            .into_iter()
            .find(|folder| is_name && [PIECES, OLD_PIECES].iter().any(|list| folder.join(list).is_file()))?;
        Some(Globe { toolkit: &self.toolkit, folder })
    }
}

/// Whether a script in the folder of a video is from the time when the kits had other names. `name` is what it is
/// called by today.
pub fn is_older(script: &Path, name: &str) -> std::io::Result<bool> {
    let call = format!("window.{name}=");
    match fs::read(script) {
        Ok(text) => Ok(!text.windows(call.len()).any(|part| part == call.as_bytes())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// The satellite pictures of one video.
#[derive(Debug)]
pub struct Globe<'a> {
    toolkit: &'a Path,
    folder: PathBuf,
}

impl Globe<'_> {
    /// A file of the pack, by today's name or the old one.
    fn read(&self, name: &str, old_name: &str) -> std::io::Result<String> {
        fs::read_to_string(self.folder.join(name)).or_else(|_| fs::read_to_string(self.folder.join(old_name)))
    }

    /// Copies the globe, its guide and its pictures to the folder of a video page. The pictures go
    /// into a script, because a page opened from disk may not use separate ones in 3D. A page of an older version
    /// keeps the globe it was made with, because it calls that one by other names.
    pub fn copy_to(&self, web: &Path) -> Result<()> {
        let scripts = web.join("kit");
        fs::create_dir_all(&scripts)?;
        let script = scripts.join("globe.js");
        if is_older(&script, "Globe")? {
            return Ok(());
        }
        fs::copy(self.toolkit.join("globe.js"), script)?;
        let guide = fs::read_to_string(self.toolkit.join("guide.md"))?;
        // one of the packs that ship with the app has no notes
        let places = self.read(NOTES, OLD_NOTES).unwrap_or_default();
        fs::write(web.join("globe.md"), format!("{guide}\n{places}"))?;
        save(&scripts.join("satellite.js"), self.script()?.as_bytes())
    }

    pub(crate) fn script(&self) -> Result<String> {
        let inline = |file: PathBuf| -> Result<String> {
            Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(fs::read(file)?)))
        };
        let mut pieces: Vec<Value> = serde_json::from_str(&self.read(PIECES, OLD_PIECES)?).map_err(Error::internal)?;
        for piece in &mut pieces {
            // packs made by older versions
            for (old, today) in [("ten", "name"), ("mem", "soft")] {
                if let Some(value) = piece.as_object_mut().and_then(|piece| piece.remove(old)) {
                    piece[today] = value;
                }
            }
            let name = format!("{}.jpg", piece["name"].as_str().unwrap_or_default());
            piece["picture"] = inline(self.folder.join(name))?.into();
        }
        let earth = inline(self.toolkit.join("earth-nasa.jpg"))?;
        Ok(format!("window.SATELLITE={}", spaced(&json!({"earth": earth, "tiles": pieces}))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wide_views_are_calmed() {
        let mut white = Vec::new();
        let picture = image::RgbImage::from_pixel(16, 16, image::Rgb([250, 250, 250]));
        picture.write_with_encoder(JpegEncoder::new_with_quality(&mut white, 95)).unwrap();
        let shade =
            |is_wide| image::load_from_memory(&repack(&white, is_wide).unwrap()).unwrap().into_rgb8()[(8, 8)][0];
        assert!((208..=212).contains(&shade(true)) && shade(false) >= 248);
        assert!(repack(b"not a picture", true).is_err());
    }

    #[test]
    fn a_png_answer_becomes_a_jpeg() {
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 90, 160, 255]));
        picture.write_with_encoder(image::codecs::png::PngEncoder::new(&mut png)).unwrap();
        let packed = repack(&png, true).unwrap();
        assert_eq!(image::guess_format(&packed).unwrap(), image::ImageFormat::Jpeg);
        let blue = image::load_from_memory(&packed).unwrap().into_rgb8()[(8, 8)][2];
        assert!((157..=163).contains(&blue));
    }

    #[test]
    fn a_pack_is_only_found_by_its_own_name() {
        let toolkit = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/kits/globe");
        let folder = tempfile::tempdir().unwrap();
        let imagery = Imagery::new(folder.path(), toolkit);
        for wrong in ["", ".", "..", "../places/ly-son", "ly-son/asia.jpg", "/", "missing"] {
            assert!(imagery.pack(wrong).is_none(), "{wrong}");
        }
        let web = folder.path().join("web");
        imagery.pack("ly-son").unwrap().copy_to(&web).unwrap();
        assert!(
            fs::read_to_string(web.join("kit/satellite.js"))
                .unwrap()
                .starts_with("window.SATELLITE={\"earth\": \"data:")
        );
        assert!(web.join("globe.md").is_file() && web.join("kit/globe.js").is_file());
    }
}
