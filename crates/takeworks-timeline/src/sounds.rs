//! What is heard with the scenes an agent drew: the voice, the effects, or all of it where only the finished mix is left.
//! The music of the page is an item of its own.

use serde::{Deserialize, Serialize};

use crate::{Item, Refused, Timeline, Track};

/// A part of the sound of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageSound {
    /// Who speaks.
    Voice,
    /// What is heard with the pictures.
    Effects,
    /// All of it with the music, when its parts were not kept.
    Whole,
}

/// How loud a part is.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Level {
    /// 1 is as loud as it was mixed, 0 to 2.
    pub volume: f64,
    /// Whether it is silent, whatever its volume.
    pub silent: bool,
}

impl Default for Level {
    fn default() -> Self {
        Self { volume: 1.0, silent: false }
    }
}

impl Level {
    /// What its samples are multiplied by.
    pub fn loudness(self) -> f64 {
        if self.silent { 0.0 } else { self.volume }
    }
}

/// How loud each part of the page is. Every scene says the same, so that undo brings it back.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageLevels {
    /// Who speaks.
    pub voice: Level,
    /// What is heard with the pictures.
    pub effects: Level,
    /// All of it, when its parts were not kept.
    pub whole: Level,
}

impl PageLevels {
    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

impl Timeline {
    fn is_drawn(&self, item: &Item) -> bool {
        item.track == Track::Main && self.media(&item.media).is_some_and(crate::Media::is_scene)
    }

    /// How loud the parts of the page are.
    pub fn page_levels(&self) -> PageLevels {
        self.items.iter().find(|item| self.is_drawn(item)).map(|item| item.sounds).unwrap_or_default()
    }

    /// Changes how loud a part of the page is, in all of its scenes.
    pub(crate) fn change_page_sound(
        &mut self,
        part: PageSound,
        volume: Option<f64>,
        silent: Option<bool>,
    ) -> Result<(), Refused> {
        let mut levels = self.page_levels();
        let level = match part {
            PageSound::Voice => &mut levels.voice,
            PageSound::Effects => &mut levels.effects,
            PageSound::Whole => &mut levels.whole,
        };
        level.volume = volume.filter(|volume| volume.is_finite()).unwrap_or(level.volume).clamp(0.0, 2.0);
        level.silent = silent.unwrap_or(level.silent);
        if self.set_page_levels(levels) { Ok(()) } else { Err(Refused::NoItem) }
    }

    /// A scene that was just put there becomes like the others.
    pub(crate) fn agree_on_sounds(&mut self, changed: &[String]) {
        let old = self.items.iter().find(|item| self.is_drawn(item) && !changed.contains(&item.id));
        if let Some(levels) = old.map(|item| item.sounds) {
            self.set_page_levels(levels);
        }
    }

    /// The answer: whether there is a scene.
    pub(crate) fn set_page_levels(&mut self, levels: PageLevels) -> bool {
        let drawn: Vec<bool> = self.items.iter().map(|item| self.is_drawn(item)).collect();
        for (item, _) in self.items.iter_mut().zip(&drawn).filter(|(_, is_drawn)| **is_drawn) {
            item.sounds = levels;
        }
        drawn.contains(&true)
    }
}
