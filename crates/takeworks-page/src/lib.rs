//! What the app writes into a video's page: hand edits, captions and whole looks.
//!
//! An agent, or the app itself, makes the page. Each layer here is one marked block at the end of
//! it, so it can be taken off or replaced without touching the rest.

mod block;
pub mod captions;
mod clips;
mod cut;
pub mod edits;
pub mod looks;
mod restyle;
mod retime;
mod text;

pub use clips::{moments_of_clip, parse_page};
pub use cut::{CutPage, DrawnCut};
pub use restyle::{CAPTION_FONTS, keep_typed_captions, restyle};
pub use retime::retime;
pub use text::escape;

use std::{fs, io, path::Path};

/// Fonts that ship with the app: `(folder, file)` inside its asset folder.
pub type Font = (&'static str, &'static str);

/// Copies fonts next to a page. `assets` is the folder with `fonts` and `page`.
pub fn copy_fonts(fonts: &[Font], assets: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    fonts.iter().try_for_each(|(folder, file)| fs::copy(assets.join(folder).join(file), to.join(file)).map(drop))
}
