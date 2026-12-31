//! Finds what a video is based on: web pages, YouTube videos, citations and satellite pictures.
//!
//! Nothing here asks an agent. Where one is needed, there is a function that writes the question and
//! another that reads the answer. What an agent answers is never trusted: pages are opened and read
//! here, quotes are looked up in them, and places are looked up on a map.
//!
//! Dropping a future stops its work, programs included.

mod address;
mod article;
pub mod citations;
mod downloaded;
mod error;
mod fragments;
mod globe;
mod imagery;
mod links;
#[cfg(test)]
mod parity;
mod program;
mod research;
mod steps;
mod web;
mod website;
mod youtube;
mod yt_dlp;

pub use downloaded::{clip_name, join_clip};
pub use error::Error;
pub use globe::{Place, asks_for_globe, locate, needs_globe, places_question, read_places};
pub use imagery::{Globe, Imagery, is_older};
pub use links::{Site, is_youtube, links};
pub use research::{Source, Suggestions, encyclopedia, read_link, read_pages, search_question};
pub use steps::Steps;
pub use web::Web;
pub use website::photograph_site;
pub use youtube::{MediaLink, ReferenceVideo, YouTubeVideo};
pub use yt_dlp::YtDlp;

/// Result of a call in this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// The first `max` letters.
fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// The outermost JSON object in what an agent said.
fn object_in(answer: &str) -> Option<serde_json::Value> {
    let (start, end) = (answer.find('{')?, answer.rfind('}')?);
    serde_json::from_str(answer.get(start..=end)?).ok()
}
