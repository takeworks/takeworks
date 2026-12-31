/// Why pictures or footage could not be prepared.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The user added a lot of photos.
    #[error("A video takes at most {0} photos")]
    TooManyPhotos(usize),
    /// The photo file is damaged, or something else.
    #[error("{0} is not a photo the app can read. It takes JPG, PNG, WebP, GIF and HEIC")]
    NotAPhoto(String),
    /// An icon, or a single pixel.
    #[error("The photo {0} is too small")]
    SmallPhoto(String),
    /// A picture of the library could not be opened.
    #[error("this picture could not be opened")]
    DamagedPicture,
    /// A video to learn from shows nothing that can be read.
    #[error("The picture in this file could not be read")]
    NoPicture,
    /// The part starts after the end.
    #[error("that part is empty: the file is {0:.1} seconds long")]
    EmptyPart(f64),
    /// A long part would fill the disk.
    #[error("take at most 180 seconds at a time")]
    LongPart,
    /// `ffmpeg` wrote nothing useful.
    #[error("this part could not be cut")]
    NotCut,
    /// A scene lost or gained frames.
    #[error("Scene {scene} came out with {found} frames instead of {expected}")]
    WrongLength {
        /// Counted from 1.
        scene: usize,
        /// What was written.
        found: u64,
        /// What the scene has.
        expected: u64,
    },
    /// The sound could not be taken apart.
    #[error(transparent)]
    Sound(#[from] takeworks_sound::Error),
    /// A program failed, or the work was called off.
    #[error(transparent)]
    Program(#[from] takeworks_programs::Error),
    /// A file could not be read or written.
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// A file of the video does not hold what it should.
    #[error("A file of the video is damaged: {0}")]
    Damaged(#[from] serde_json::Error),
}

impl Error {
    /// Whether the message helps the user. The others belong in the log.
    pub fn is_for_user(&self) -> bool {
        match self {
            Self::Sound(e) => e.is_for_user(),
            Self::Program(_) | Self::Io(_) | Self::Damaged(_) => false,
            _ => true,
        }
    }
}
