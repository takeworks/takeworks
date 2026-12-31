//! Tells every open window what changed.

use serde_json::{Value, json};
use takeworks_video::Video;
use tokio::sync::broadcast;

/// How many notes a slow window may miss before it has to ask for everything again.
const MOST: usize = 400;

/// Where notes for the windows go. Clones share it.
#[derive(Debug, Clone)]
pub struct Events(broadcast::Sender<Value>);

impl Default for Events {
    fn default() -> Self {
        Self(broadcast::channel(MOST).0)
    }
}

impl Events {
    /// Sends a note, such as `{"projects": 1}`. Nobody has to listen.
    pub fn send(&self, note: Value) {
        let _ = self.0.send(note);
    }

    /// Hears every note from now on.
    pub fn listen(&self) -> broadcast::Receiver<Value> {
        self.0.subscribe()
    }

    pub(crate) fn changed(&self, video: &Video) {
        self.send(json!({"id": video.id, "v": video.revision}));
    }

    pub(crate) fn removed(&self, id: &str) {
        self.send(json!({"id": id, "v": -1}));
    }
}
