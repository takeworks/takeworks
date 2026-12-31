//! Folders that are used where they are.

use std::{
    fs,
    path::{Path, PathBuf},
};

use takeworks_library::{Error, FolderState, FootageEdit, Library, VideoRef};

const VIDEO: VideoRef = VideoRef { id: "v", project: Some("p") };

fn picture(file: &Path, shade: u8) {
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    image::RgbImage::from_pixel(64, 48, image::Rgb([shade; 3])).save(file).unwrap();
}

fn home() -> (tempfile::TempDir, Library, PathBuf) {
    let home = tempfile::tempdir().unwrap();
    let library = Library::new(home.path().join("built-in"), home.path().join("user"));
    let trip = home.path().join("Trip");
    picture(&trip.join("hill.png"), 40);
    picture(&trip.join("day 2/lake.png"), 90);
    (home, library, trip)
}

fn names(library: &Library) -> Vec<String> {
    library.footage().unwrap().into_iter().map(|file| file.name).collect()
}

#[test]
fn a_name_with_a_space_can_be_written_with_a_dash() {
    let (home, library, _trip) = home();
    picture(&home.path().join("Island trip/coast from above.png"), 10);
    picture(&home.path().join("Island/rock.png"), 20);
    for folder in ["Island trip", "Island"] {
        library.link_folder(&home.path().join(folder), "all").unwrap();
    }
    let named = |text: &str| {
        let found = library.mentioned(VIDEO, text).unwrap();
        let folders = found.folders.into_iter().map(|folder| folder.name);
        folders.chain(found.files.into_iter().map(|file| file.name)).collect::<Vec<_>>()
    };
    assert_eq!(named("use @island-trip now"), ["Island trip"]);
    assert_eq!(named("use @Island_trip and @coast-from-above"), ["Island trip", "coast from above.png"]);
    assert_eq!(named("only @Island please"), ["Island"]);
    assert!(named("not @Island-2 or @Island-trips").is_empty());
}

#[test]
fn a_date_in_the_name_or_the_place_is_kept() {
    let (_home, library, trip) = home();
    picture(&trip.join("IMG_20260314_093000.png"), 10);
    picture(&trip.join("2026-07-02 beach/shell.png"), 20);
    library.link_folder(&trip, "all").unwrap();
    let mut taken: Vec<_> = library.footage().unwrap().into_iter().filter_map(|file| file.taken).collect();
    taken.sort();
    assert_eq!(taken, ["2026-03-14", "2026-07-02"]);
}

#[test]
fn files_are_used_where_they_are_and_new_ones_are_seen() {
    let (home, library, trip) = home();
    for (name, text) in [("notes.txt", "x"), (".hidden.png", "x"), ("My password.png", "x"), ("broken.png", "x")] {
        fs::write(trip.join(name), text).unwrap();
    }
    picture(&trip.join("Photos Library.photoslibrary/inside.png"), 1);
    let folder = library.link_folder(&trip, "all").unwrap();
    assert_eq!(names(&library), ["lake.png", "hill.png"]);
    assert_eq!(library.link_folder(&trip, "all").unwrap().id, folder.id, "the same folder is linked once");

    let lake = library.footage().unwrap().remove(0);
    assert!(library.footage_file(&lake).ends_with("day 2/lake.png"));
    assert!(!home.path().join("user/footage/files").exists(), "nothing is copied");
    assert!(library.drawn_thumbnail(&lake).unwrap().is_file());

    assert!(!library.scan_folders().unwrap(), "nothing changed");
    picture(&trip.join("sea.png"), 200);
    fs::remove_file(trip.join("hill.png")).unwrap();
    assert!(library.scan_folders().unwrap());
    assert_eq!(names(&library), ["lake.png", "sea.png"]);
    assert_eq!(library.footage().unwrap()[0].id, lake.id);

    // what is in the folder belongs to the user
    let edit = FootageEdit { name: Some("Pond".into()), ..FootageEdit::default() };
    assert!(matches!(library.edit_footage(&lake.id, &edit), Err(Error::LinkedFootage)));
    assert!(matches!(library.remove_footage(&lake.id), Err(Error::LinkedFootage)));
    library.unlink_folder(&folder.id).unwrap();
    assert!(names(&library).is_empty() && library.linked_folders().unwrap().is_empty());
    assert!(trip.join("day 2/lake.png").is_file() && trip.join("sea.png").is_file());
}

#[test]
fn two_folders_keep_their_own_names() {
    let (home, library, trip) = home();
    let other = home.path().join("old/Trip");
    picture(&other.join("hill.png"), 10);
    library.link_folder(&trip, "all").unwrap();
    let second = library.link_folder(&other, "project:p").unwrap();
    assert_eq!(second.name, "Trip 2");
    assert_eq!(names(&library), ["lake.png", "hill.png", "hill 2.png"]);

    let mentioned = library.mentioned(VIDEO, "use @trip 2 and @lake").unwrap();
    assert_eq!(mentioned.folders.iter().map(|folder| folder.name.as_str()).collect::<Vec<_>>(), ["Trip 2"]);
    assert_eq!(mentioned.files.len(), 1);
    let stranger = VideoRef { id: "w", project: None };
    assert!(library.mentioned(stranger, "@trip 2").unwrap().folders.iter().all(|folder| folder.name == "Trip"));

    // the project is gone, the folder stays for everyone
    library.release_footage("project:p").unwrap();
    assert!(library.linked_folders().unwrap().iter().all(|folder| folder.scope == "all"));
}

#[test]
fn a_folder_that_is_gone_says_so_and_can_be_chosen_again() {
    let (home, library, trip) = home();
    let folder = library.link_folder(&trip, "all").unwrap();
    let before = library.footage().unwrap();
    let moved = home.path().join("Moved");
    fs::rename(&trip, &moved).unwrap();

    library.scan_folders().unwrap();
    let view = library.folder_views().unwrap().remove(0);
    assert_eq!((view.state, view.files), (FolderState::Missing, 2));
    assert!(names(&library).is_empty());
    let mentioned = library.mentioned(VIDEO, "@Trip").unwrap();
    assert!(mentioned.folders.is_empty() && mentioned.missing == ["Trip"]);

    library.relink_folder(&folder.id, &moved).unwrap();
    assert_eq!(library.footage().unwrap(), before, "the same files are the same");
}

#[test]
fn a_folder_with_too_much_in_it_is_refused() {
    let (home, library, trip) = home();
    library.link_folder(&trip, "all").unwrap();
    assert!(matches!(library.link_folder(home.path(), "all"), Err(Error::FolderTooWide)), "it holds the library");
    assert!(matches!(library.link_folder(&home.path().join("user/footage"), "all"), Err(Error::FolderTooWide)));
    assert!(matches!(library.link_folder(&std::env::home_dir().unwrap(), "all"), Err(Error::FolderTooWide)));
    assert!(matches!(library.link_folder(&trip.join("nothing"), "all"), Err(Error::NoSuchFolder)));
    assert!(matches!(library.link_folder(&trip, "elsewhere"), Err(Error::BadScope)));
}
