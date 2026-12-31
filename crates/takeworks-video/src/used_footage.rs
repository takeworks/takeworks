use crate::video::lenient;

lenient! {
    /// Which of the user's files are in the video. Written when the page was checked.
    pub struct FootageReport {
        /// Files in it.
        pub used: Vec<UsedFile>,
        /// Files and folders the user named that are not in it.
        pub unused: Vec<UnusedFile>,
        /// Linked folders the user named or that files came from.
        pub folders: Vec<UsedFolder>,
    }
}

lenient! {
    /// A file an agent chose from a folder, and what it saw in it. The narration is written from this.
    pub struct SeenFile {
        /// The file in the library.
        pub id: String,
        /// The name the user knows.
        pub name: String,
        /// The linked folder it is in.
        pub folder: String,
        /// When it was taken, empty when nothing says it.
        pub taken: String,
        /// What it shows.
        pub shows: String,
    }
}

lenient! {
    /// A file in the video.
    pub struct UsedFile {
        /// The name the user knows.
        pub name: String,
        /// The linked folder it came from, empty for a file in the library.
        pub folder: String,
        /// Seconds at which it appears or is heard. Empty when the page does not say.
        pub at: Vec<f64>,
    }
}

lenient! {
    /// A file or folder the user named that is not in the video.
    pub struct UnusedFile {
        /// Its name.
        pub name: String,
        /// Why, when it is known.
        pub reason: String,
    }
}

lenient! {
    /// A linked folder.
    pub struct UsedFolder {
        /// Its name.
        pub name: String,
        /// How many of its files are in the video.
        pub used: i64,
        /// How many it holds.
        pub files: i64,
    }
}
