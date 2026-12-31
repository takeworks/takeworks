//! Videos the user makes without an agent.

use std::{fs, sync::Arc};

use takeworks_timeline::Timeline;
use takeworks_video::{Frame, StepName, Steps, StoredTimeline, Video, new_id};

use super::Maker;
use crate::{Desk, Error, Result, production::now, text::typed_line, work::busy};

/// The longest title.
const LONGEST_TITLE: usize = 80;

/// What a video without an agent starts from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ByHand {
    /// Its title. Without one the app gives it a name.
    pub title: Option<String>,
    /// Its frame, such as `9x16`. Vertical without one.
    pub aspect: Option<String>,
    /// The project it belongs to.
    pub project: Option<String>,
}

impl Desk {
    /// Makes an empty video that no agent works on. Nothing starts: whoever fills it says when to export.
    ///
    /// Its only step is the export. A caller that needs more of them lists them in `chosen_tools`.
    pub async fn create_by_hand(self: &Arc<Self>, new: ByHand) -> Result<Maker> {
        let desk = self.clone();
        let video = busy(move |_| desk.empty_video(&new)).await?;
        let maker = self.maker(self.productions.add(video));
        maker.production.change(|_| ());
        Ok(maker)
    }

    fn empty_video(&self, new: &ByHand) -> Result<Video> {
        let frame = match &new.aspect {
            Some(code) => Frame::from_code(code).ok_or(Error::Refused("That frame isn't available"))?,
            None => Frame::VERTICAL,
        };
        if let Some(project) = &new.project
            && self.library.project(project)?.is_none()
        {
            return Err(Error::Refused("No such project"));
        }
        let language = self.crew.language();
        let untitled = if language.is_english() { "Untitled" } else { "Chưa đặt tên" };
        let title = typed_line(new.title.as_deref().unwrap_or_default(), LONGEST_TITLE);
        let title = if title.is_empty() { untitled } else { &title };
        let id = new_id();
        fs::create_dir_all(self.videos.web(&id))?;
        Ok(Video {
            id,
            name: self.productions.unique_title(title, ""),
            language: Some(if language.is_english() { "en" } else { "vi" }.to_owned()),
            aspect: Some(frame.code.to_owned()),
            project: new.project.clone(),
            created: now(),
            by_hand: true,
            timeline: StoredTimeline::Known(Timeline::default()),
            // nothing is left for an agent to choose
            tools_chosen: true,
            steps: Steps::new([StepName::Export]),
            ..Video::default()
        })
    }
}
