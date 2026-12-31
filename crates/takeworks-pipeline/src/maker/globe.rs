//! Satellite pictures for a video about real places. Without them the video is drawn all the same.

use std::path::Path;

use serde_json::Value;
use takeworks_prompts::{Kit, SATELLITE_NOTE};
use takeworks_sources::{Place, locate, needs_globe, places_question, read_places};
use takeworks_video::Video;

use super::{Maker, Question};
use crate::{Result, production::json_of};

fn pack(video: &Video) -> Option<&str> {
    video.globe.as_ref()?.as_str().filter(|pack| !pack.is_empty())
}

impl Maker {
    /// Finds the places and fetches their pictures, once.
    pub(super) async fn prepare_globe(&self) -> Result<()> {
        let video = self.video();
        let known: Vec<Place> =
            video.places.iter().filter_map(|place| serde_json::from_value(place.clone()).ok()).collect();
        if known.is_empty() {
            if pack(&video).is_some() || video.satellite_tried {
                return Ok(());
            }
            let is_painted = self.look_kit().await? == Some(Kit::Paintings);
            if !needs_globe(&video, video.globe_asked, video.about_place, is_painted) {
                return Ok(());
            }
        }
        self.production.change(|video| video.satellite_tried = true);
        if let Err(e) = self.fetch_globe(&video, known).await {
            self.production.change(|video| video.satellite_error = Some(crate::text::cut(&e.to_string(), 300)));
            self.production.step("The satellite pictures could not be fetched, so the video goes on without the globe");
        }
        Ok(())
    }

    async fn fetch_globe(&self, video: &Video, mut places: Vec<Place>) -> Result<()> {
        if places.is_empty() {
            self.production.step("Finding the places on the map");
            let question = format!("Answer in plain text and use no tools.\n\n{}", places_question(&video.script));
            let answer = self.ask(Question::short(90), &question).await?;
            for place in read_places(&answer) {
                places.extend(locate(&place).await?);
            }
        }
        if places.is_empty() {
            return Ok(());
        }
        self.production.step("Downloading satellite pictures");
        let frame = video.frame();
        let pack = self.desk.imagery.prepare(&places, (frame.width, frame.height)).await?;
        self.production.change(|video| {
            video.globe = Some(Value::String(pack));
            video.places = places.iter().map(json_of).collect();
        });
        Ok(())
    }

    pub(super) fn copy_globe(&self, web: &Path) -> Result<()> {
        let pack = self.production.read(|video| pack(video).map(str::to_owned));
        if let Some(globe) = pack.and_then(|pack| self.desk.imagery.pack(&pack)) {
            globe.copy_to(web)?;
        }
        Ok(())
    }

    /// The user asks for the globe when the video already exists. The answer is what to tell the agent.
    pub(super) async fn globe_on_request(&self, web: &Path) -> Result<String> {
        let is_new = self.production.read(|video| video.globe_asked && !video.script.is_empty());
        if !is_new || web.join("globe.md").exists() {
            return Ok(String::new());
        }
        self.prepare_globe().await?;
        self.copy_globe(web)?;
        let has_globe = self.production.read(|video| pack(video).is_some());
        Ok(if has_globe { format!("\n\n{}", SATELLITE_NOTE.trim()) } else { String::new() })
    }
}
