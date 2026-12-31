use serde::{Deserialize, Serialize};
use takeworks_library::FootageKind;

/// A part of one of the user's files, copied into a video.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    /// Name of the copy, such as `my-cat-2`. The page uses it.
    pub clip: String,
    /// What it is.
    pub kind: FootageKind,
    /// The file in the library.
    pub id: String,
    /// The name the user knows.
    pub name: String,
    /// Source to show on screen, if the user gave one.
    pub credit: String,
    /// The linked folder the file is in. Empty for a file in the library.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub folder: String,
    /// Second of the original where it starts. `None` for a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<f64>,
    /// Whether there is sound. `None` for a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<bool>,
    /// Length. `None` for a picture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// Width in pixels. `None` for a sound.
    #[serde(rename = "w", skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Height in pixels. `None` for a sound.
    #[serde(rename = "h", skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}
