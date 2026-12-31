//! Clearer voice settings for clips and the user's own audio recordings.

use serde::{Deserialize, Serialize};

use crate::{Kind, Media};

/// How strongly steady noise and rumble are reduced and speech loudness is evened out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClearVoice {
    /// As recorded.
    #[default]
    Off,
    /// Gentle cleanup that keeps room tone natural.
    Light,
    /// Balanced noise reduction and speech leveling.
    Normal,
    /// Stronger noise reduction and leveling for noisy rooms or loud music.
    Strong,
}

impl ClearVoice {
    /// Whether no voice cleanup is applied.
    pub fn is_off(&self) -> bool {
        *self == Self::Off
    }

    /// Lowercase name used on disk and in JSON.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Light => "light",
            Self::Normal => "normal",
            Self::Strong => "strong",
        }
    }
}

impl Media {
    /// Whether this file can use clearer voice: video clips with sound and the user's own audio recordings,
    /// not drawn scenes, library songs, page music, or shipped sound effects.
    pub fn can_clear_voice(&self) -> bool {
        self.sound
            && matches!(self.kind, Kind::Video | Kind::Audio)
            && !self.is_page_music()
            && !self.footage.starts_with("music:")
            && !self.footage.starts_with("sound:")
    }
}
