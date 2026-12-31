//! Where things live: what ships with the app, what the user makes, and their settings.
use crate::system::home;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Folders {
    /// Scripts, fonts, kits and sounds that videos use.
    pub assets: PathBuf,
    /// The built interface.
    pub ui: PathBuf,
    /// Built-in templates, which the app calls skills.
    pub skills: PathBuf,
    /// Programs that ship with the app: ffmpeg, whisper-cli, our own programs and the Swift helpers. Missing when running from source.
    pub tools: PathBuf,
    /// Programs the app fetches for itself when they are first needed.
    pub fetched: PathBuf,
    /// Folders that may hold the model for hearing speech. The first is where the app installs it.
    pub hearing: Vec<PathBuf>,
    /// The voices and the model for hearing, once the user installed them.
    pub voices: PathBuf,
    /// A folder where the project was developed before. It may hold a voice and the model.
    pub workshop: Option<PathBuf>,
    /// Videos.
    pub videos: PathBuf,
    /// Templates from the community site.
    pub community: PathBuf,
    /// The user's templates, projects, music and footage.
    pub library: PathBuf,
}

impl Folders {
    /// `TAKEWORKS_RESOURCES` and `TAKEWORKS_DATA` replace the usual places, for tests and development.
    pub fn from_env() -> Self {
        let resources = from_env("TAKEWORKS_RESOURCES")
            .or_else(shipped_resources)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf());
        let data = from_env("TAKEWORKS_DATA").unwrap_or_else(data_dir);
        Self::new(&resources, &data)
    }

    pub fn new(resources: &Path, data: &Path) -> Self {
        let (voices, workshop) = voice_folders();
        let old_model = workshop.as_ref().map(|folder| folder.join(".cache/whisper"));
        Self {
            assets: resources.join("assets"),
            ui: resources.join("apps/ui/dist"),
            skills: resources.join("skills"),
            tools: resources.join("tools"),
            fetched: data.join("programs"),
            hearing: std::iter::once(voices.join("hearing")).chain(old_model).collect(),
            voices,
            workshop,
            videos: data.join("videos"),
            community: data.join("community"),
            library: data.join("library"),
        }
    }

    /// One of our own programs. They ship with the tools; `cargo build --workspace` leaves them next to the app.
    pub fn program(&self, name: &str) -> PathBuf {
        let name = format!("{name}{}", std::env::consts::EXE_SUFFIX);
        let shipped = self.tools.join(&name);
        if shipped.is_file() {
            return shipped;
        }
        std::env::current_exe().unwrap_or_default().with_file_name(name)
    }

    /// Creates the folders the user's work goes into.
    pub fn create(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.videos)?;
        std::fs::create_dir_all(&self.library)
    }
}

/// `TakeWorks.app/Contents/Resources/app`, filled by `scripts/release.sh`. A plain `cargo build` does not have it.
fn shipped_resources() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?;
    // Windows: the folder `app` next to the program. `canonicalize` would add a `\\?\` that ffmpeg refuses
    let app = if cfg!(target_os = "macos") {
        program.canonicalize().ok()?.parent()?.parent()?.join("Resources/app")
    } else {
        program.parent()?.join("app")
    };
    Some(app).filter(|x| x.join("apps/ui/dist/index.html").is_file())
}

/// Settings live apart from the user's work, so sharing or backing up videos never includes a key.
pub fn config_dir() -> PathBuf {
    from_env("TAKEWORKS_CONFIG").unwrap_or_else(settings_dir)
}

/// The folder with the voices and the model for hearing, and the one of a computer where shorts-kit was set up.
/// `TAKEWORKS_VOICES` replaces both.
fn voice_folders() -> (PathBuf, Option<PathBuf>) {
    match from_env("TAKEWORKS_VOICES") {
        Some(folder) => (folder, None),
        None => (home().join(".local/share/shortskit"), Some(home().join("Workspaces/OpenSources/shorts-kit"))),
    }
}

/// Another address for ElevenLabs, for tests with a server of this computer.
pub fn test_address() -> Option<String> {
    std::env::var("TAKEWORKS_ELEVENLABS").ok().filter(|address| address.starts_with("http://127.0.0.1:"))
}

fn from_env(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|x| !x.is_empty()).map(PathBuf::from)
}

/// Videos and the user's library.
fn data_dir() -> PathBuf {
    if cfg!(target_os = "macos") {
        return home().join("Library/Application Support/TakeWorks");
    }
    // not `%LOCALAPPDATA%\TakeWorks`: the installer puts the program there and empties it when uninstalling
    from_env("LOCALAPPDATA").unwrap_or_else(|| home().join(".local/share")).join("TakeWorks Data")
}

fn settings_dir() -> PathBuf {
    match from_env("APPDATA") {
        Some(roaming) if cfg!(windows) => roaming.join("TakeWorks"),
        _ => home().join(".config/shortskit"),
    }
}
