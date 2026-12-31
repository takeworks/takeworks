//! When a video gets a globe with satellite pictures, and where on Earth its places are.
//!
//! Places come from OpenStreetMap through Nominatim, which has to be credited on screen.

use std::{
    f64::consts::PI,
    sync::LazyLock,
    time::{Duration, Instant},
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use takeworks_video::Video;
use tokio::sync::Mutex;

use crate::{Result, cut, imagery::fetch, object_in};

/// Radius in km.
pub(crate) const EARTH: f64 = 6371.0;
/// The closest zoom level with sharp pictures.
const SHARPEST: i32 = 14;
/// Pixels across a frame.
const FRAME_WIDTH: f64 = 1080.0;
const MAX_PLACES: usize = 3;
const MAPS: &str = "https://nominatim.openstreetmap.org/search";
/// The map service allows one search a second.
const BETWEEN_SEARCHES: Duration = Duration::from_millis(1100);

static ASKS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(satellite|globe|google earth|fly over|vệ tinh|địa cầu|quả cầu|nhìn từ vũ trụ)\b").unwrap()
});
static REFUSES: LazyLock<Regex> = LazyLock::new(|| {
    let no = r"(?i)\b(?:no|without|avoid|don'?t|không|đừng|bỏ)\b[^.,;!?\n]{0,24}";
    Regex::new(&format!(r"{no}\b(satellite|globe|vệ tinh|quả cầu|địa cầu)\b")).unwrap()
});

/// Whether a text asks for a globe or satellite pictures.
pub fn asks_for_globe(text: &str) -> bool {
    ASKS.is_match(text) && !REFUSES.is_match(text)
}

/// Whether a video gets a globe. `asked`: the user asked for one later. `about_place`: the story
/// happens at a real place. `is_painted`: its template paints every scene itself.
pub fn needs_globe(video: &Video, asked: bool, about_place: bool, is_painted: bool) -> bool {
    if video.is_cut || is_painted || REFUSES.is_match(&video.idea) {
        return false;
    }
    // a template with its own look wins over photographs
    asked || asks_for_globe(&video.idea) || about_place && video.templates.iter().all(|t| t.look.is_empty())
}

/// Asks an agent which places the viewer has to see.
pub fn places_question(script: &[String]) -> String {
    format!(
        r#"This is the narration of a short video:
<narration>
{}
</narration>
List the real places on Earth, at most 3, that a viewer needs to SEE on a map to follow it: where something is, how far, from where to where. Leave out places only mentioned in passing. An empty list is a good answer.
For each: "name" as it should be written on screen in the language of the narration, "search" the full English name with region and country for a map search, "lat" and "lon" roughly.
Return only JSON: {{"places": [{{"name": "", "search": "", "lat": 0, "lon": 0}}]}}"#,
        script.join("\n")
    )
}

/// A place as an agent described it.
#[derive(Debug, Clone, PartialEq)]
pub struct NamedPlace {
    name: String,
    search: String,
    roughly: Option<(f64, f64)>,
}

/// A place found on the map.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// As written on screen.
    pub name: String,
    /// Degrees.
    pub lat: f64,
    /// Degrees.
    pub lon: f64,
    /// About how many km across.
    pub size: f64,
}

fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok()).filter(|n| n.is_finite())
}

/// Reads the answer to [`places_question`].
pub fn read_places(answer: &str) -> Vec<NamedPlace> {
    let answer = object_in(answer).unwrap_or_default();
    let places = answer["places"].as_array().into_iter().flatten().filter_map(|place| {
        let search = place["search"].as_str().filter(|search| !search.is_empty())?;
        let name = place["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(search);
        let roughly = number(&place["lat"]).zip(number(&place["lon"]));
        Some(NamedPlace { name: cut(name, 60), search: cut(search, 200), roughly })
    });
    places.take(MAX_PLACES).collect()
}

/// Km between two points, each as latitude and longitude.
pub(crate) fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    let [lat_a, lon_a, lat_b, lon_b] = [a.0, a.1, b.0, b.1].map(f64::to_radians);
    let half = |x: f64| (x / 2.0).sin().powi(2);
    2.0 * EARTH * (half(lat_b - lat_a) + lat_a.cos() * lat_b.cos() * half(lon_b - lon_a)).sqrt().asin()
}

fn round(n: f64, digits: i32) -> f64 {
    let scale = 10_f64.powi(digits);
    (n * scale).round() / scale
}

/// The first search result that is where the agent said. Its own numbers are only good enough to
/// catch another place of the same name.
fn choose(place: &NamedPlace, results: &Value) -> Option<Place> {
    results.as_array()?.iter().find_map(|found| {
        let (lat, lon) = (number(&found["lat"])?, number(&found["lon"])?);
        let edges: Vec<f64> = found["boundingbox"].as_array()?.iter().filter_map(number).collect();
        let &[south, north, west, east] = edges.as_slice() else { return None };
        let tall = distance((south, lon), (north, lon));
        let wide = distance((lat, west), (lat, east.min(west + 179.0)));
        let size = tall.max(wide).min(6000.0);
        let away = place.roughly.map_or(0.0, |roughly| distance((lat, lon), roughly));
        let is_there = away <= size.max(150.0);
        is_there.then(|| Place {
            name: place.name.clone(),
            lat: round(lat, 4),
            lon: round(lon, 4),
            size: size.max(1.0),
        })
    })
}

/// Looks a place up on the map.
pub async fn locate(place: &NamedPlace) -> Result<Option<Place>> {
    static LAST: Mutex<Option<Instant>> = Mutex::const_new(None);
    let mut last = LAST.lock().await;
    if let Some(last) = *last {
        tokio::time::sleep(BETWEEN_SEARCHES.saturating_sub(last.elapsed())).await;
    }
    let query = percent_encoding::utf8_percent_encode(&place.search, percent_encoding::NON_ALPHANUMERIC);
    let answer = fetch(&format!("{MAPS}?q={query}&format=jsonv2&limit=5")).await;
    *last = Some(Instant::now());
    drop(last);
    let results = serde_json::from_slice(&answer?).map_err(crate::Error::internal)?;
    Ok(choose(place, &results))
}

impl Place {
    /// Km on the ground under one pixel at a zoom level.
    fn pixel(&self, zoom: i32) -> f64 {
        2.0 * PI * EARTH * self.lat.to_radians().cos() / 2_f64.powi(zoom) / 256.0
    }

    /// Zoom levels from a whole region down to the place itself.
    pub(crate) fn levels(&self) -> Vec<i32> {
        let close = (self.size * 0.6).max(4.5);
        let closest = (self.pixel(0) * FRAME_WIDTH / close).log2().ceil() as i32;
        let mut levels: Vec<i32> = (6..=closest.clamp(6, SHARPEST)).rev().step_by(2).collect();
        levels.reverse();
        levels
    }
}

/// Tells the agent where the places are. `across`: km across the frame seen from a distance of 1.
pub(crate) fn notes(places: &[Place], across: f64) -> String {
    let mut lines = vec![
        "## Places in this video (positions checked on the map)\n".to_owned(),
        format!("- In this frame, `distance` 1 shows about {across:.0} km across."),
        "- Closer than the nearest distance given for a place, the imagery breaks up: switch to a drawn scene instead."
            .to_owned(),
    ];
    for place in places {
        let Place { name, lat, lon, size } = place;
        let sharpest = place.levels().last().copied().unwrap_or(SHARPEST);
        let nearest = FRAME_WIDTH * place.pixel(sharpest) / 2.1 / across;
        let whole = nearest.max(size * 1.35 / across);
        let region = (whole * 12.0).min(4.1);
        lines.push(format!(
            "- {name}: [{lon:?},{lat:?}], about {size:.0} km across. Whole place in frame: `{{lon:{lon:?}, lat:{lat:?}, distance:{whole:.4}}}`. Nearest allowed: `distance` {nearest:.4}. Region around it: `distance` {region:.3}."
        ));
    }
    for (a, b) in places.iter().zip(places.iter().skip(1)) {
        let apart = distance((a.lat, a.lon), (b.lat, b.lon));
        let both = (apart * 1.6 / across).min(4.1);
        lines.push(format!(
            "- {} to {}: {apart:.0} km in a straight line. Both in frame: `distance` {both:.3}, centred between them.",
            a.name, b.name
        ));
    }
    lines.push("- Add to the source line: \"Places: OpenStreetMap contributors\".".to_owned());
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_namesake_far_away_is_not_the_place() {
        let paris = &read_places(
            r#"Sure: {"places": [{"name": "Paris", "search": "Paris, France", "lat": 48.9, "lon": "2.3"}, {"name": "x"}]}"#,
        )[0];
        let texas = json!({"lat": "33.66", "lon": "-95.55", "boundingbox": ["33.6", "33.7", "-95.6", "-95.4"]});
        let france = json!({"lat": "48.853491", "lon": "2.348800", "boundingbox": ["48.81", "48.90", "2.22", "2.47"]});
        let found = choose(paris, &json!([texas, france])).unwrap();
        assert_eq!((found.lat, found.lon), (48.8535, 2.3488));
        assert!(choose(paris, &json!([texas])).is_none());
        assert!(choose(paris, &json!([{"lat": "48.8", "lon": "2.3"}])).is_none());
        assert!(read_places("no places").is_empty());
    }
}
