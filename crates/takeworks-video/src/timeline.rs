//! The timeline in the file of a video.

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use takeworks_timeline::Timeline;

/// A timeline, or whatever a newer version wrote there. That is kept as it is, so nothing is ever lost.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum StoredTimeline {
    /// One that this version understands.
    Known(#[serde(deserialize_with = "read")] Timeline),
    /// Nothing, or something from a newer version.
    Unknown(Value),
}

/// A video of an older version has texts without a row.
fn read<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timeline, D::Error> {
    Timeline::deserialize(deserializer).map(Timeline::with_rows)
}

impl Default for StoredTimeline {
    fn default() -> Self {
        Self::Unknown(Value::Null)
    }
}

impl StoredTimeline {
    /// The timeline, if there is one that can be read.
    pub fn known(&self) -> Option<&Timeline> {
        match self {
            Self::Known(timeline) => Some(timeline),
            Self::Unknown(_) => None,
        }
    }

    /// The timeline to change it.
    pub fn known_mut(&mut self) -> Option<&mut Timeline> {
        match self {
            Self::Known(timeline) => Some(timeline),
            Self::Unknown(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use crate::Video;

    /// What a version does that has never heard of a field.
    fn saved_by(video: &Value) -> Value {
        let mut read: Video = serde_json::from_value(video.clone()).unwrap();
        read.name = "New name".into();
        read.to_json().unwrap()
    }

    #[test]
    fn a_newer_timeline_is_never_lost() {
        let usual = json!({"revision": 4, "media": [{"id": "m1", "clip": "a"}], "items": [{"id": "i2", "media": "m1", "length": 9}], "next": 2});
        let newer = json!({"revision": 4, "items": [{"id": "i2", "track": "captions", "text": "Hi"}]});
        let video = json!({"id": "v-a", "timeline": usual});
        let read: Video = serde_json::from_value(video.clone()).unwrap();
        assert_eq!(read.timeline.known().unwrap().items[0].length, 9);
        assert_eq!(saved_by(&video)["timeline"]["items"][0]["length"], 9);

        let video = json!({"id": "v-a", "timeline": newer});
        let read: Video = serde_json::from_value(video.clone()).unwrap();
        assert!(read.timeline.known().is_none());
        assert_eq!(saved_by(&video)["timeline"], newer);
        assert!(saved_by(&json!({"id": "v-a"})).get("timeline").is_none());
    }
}
