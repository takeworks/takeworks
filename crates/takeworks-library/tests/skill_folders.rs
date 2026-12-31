//! Skills passed on as folders.

use std::fs;

use takeworks_library::{Error, Library, TemplateEdit};

#[test]
fn a_skill_is_saved_as_a_folder_and_added_again() {
    let home = tempfile::tempdir().unwrap();
    let library = Library::new(home.path().join("built-in"), home.path().join("user"));
    let edit = TemplateEdit {
        name: "My year".into(),
        description: "A year in photos".into(),
        story: "Oldest first.".into(),
        ..TemplateEdit::default()
    };
    let slug = library.save_template(&edit).unwrap();
    let own = home.path().join("user/skills").join(&slug);
    fs::create_dir_all(own.join("demo")).unwrap();
    image::RgbImage::new(8, 8).save(own.join("demo/1.jpg")).unwrap();
    fs::create_dir_all(own.join("examples")).unwrap();
    fs::write(own.join("examples/page.html"), "private").unwrap();

    let sent = library.save_skill_folder(&slug, home.path()).unwrap();
    assert!(sent.join("SKILL.md").is_file() && sent.join("demo/1.jpg").is_file());
    assert!(!sent.join("examples").exists(), "the page of the video stays here");
    assert_ne!(library.save_skill_folder(&slug, home.path()).unwrap(), sent, "nothing is overwritten");

    fs::create_dir_all(sent.join("examples")).unwrap();
    fs::write(sent.join("examples/page.html"), "from a stranger").unwrap();
    let added = library.add_skill_folder(&sent).unwrap();
    assert_ne!(added, slug);
    let skill = library.template(&added).unwrap().unwrap();
    assert_eq!((skill.name.as_str(), skill.story.as_str(), skill.pictures.len()), ("My year 2", "Oldest first.", 1));
    assert!(!home.path().join("user/skills").join(&added).join("examples").exists());

    let empty = home.path().join("holiday");
    fs::create_dir_all(&empty).unwrap();
    assert!(matches!(library.add_skill_folder(&empty), Err(Error::NotASkill)));
}
