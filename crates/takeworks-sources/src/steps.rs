//! Tells the user what is happening.

use std::{fmt, sync::Arc};

/// Receives short lines such as "Getting the video reader, 1 of 53 MB".
#[derive(Clone)]
pub struct Steps(Arc<dyn Fn(String) + Send + Sync>);

impl Steps {
    /// Calls `show` with every line.
    pub fn new(show: impl Fn(String) + Send + Sync + 'static) -> Self {
        Self(Arc::new(show))
    }

    /// Nobody is watching.
    pub fn silent() -> Self {
        Self::new(drop)
    }

    /// Shows a line.
    pub fn say(&self, line: impl Into<String>) {
        (self.0)(line.into());
    }
}

impl fmt::Debug for Steps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Steps")
    }
}
