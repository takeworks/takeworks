//! Errors returned by this crate. The messages are written for the person using the app.

use std::path::PathBuf;

/// Why a call failed.
#[derive(Debug, thiserror::Error)]
#[allow(missing_docs, reason = "the messages say what each one means")]
pub enum Error {
    #[error("This is not a place where a video can be saved")]
    BadTarget,
    #[error("That folder is gone, pick another place")]
    NoTargetFolder,
    #[error("Could not save to {}: {reason}", folder.display())]
    NotSaved { folder: PathBuf, reason: std::io::Error },
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("The file of this video is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}
