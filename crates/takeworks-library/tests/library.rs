//! Uses the library the way the app does, on real files in a temporary folder.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    process::Command,
};

use takeworks_library::{
    CommunityTemplate, Error, FootageEdit, FootageKind, Library, ProjectEdit, Rule, StyleEdit, TemplateEdit, VideoRef,
};
use tempfile::TempDir;

fn library() -> (TempDir, Library) {
    let home = tempfile::tempdir().unwrap();
    let (built_in, user) = (home.path().join("built-in"), home.path().join("user"));
    fs::create_dir_all(built_in.join("neon/demo")).unwrap();
    fs::create_dir_all(built_in.join("Not A Slug")).unwrap();
    fs::create_dir_all(user.join("music")).unwrap();
    fs::write(built_in.join("neon/SKILL.md"), "---\nname: Neon\nname_vi: Đèn neon\ndescription: Bright\ndescription_vi: Sáng\npack: city\nclock: on\npalette: #FF0000 #00ff00\n---\n## Story\nFast.\n## Look\nGlow.\n## Captions\nBig.\n").unwrap();
    fs::write(built_in.join("neon/demo/1.jpg"), "x").unwrap();
    fs::write(built_in.join("Not A Slug/SKILL.md"), "---\nname: x\n---\n## Look\nx\n").unwrap();
    fs::write(user.join("music/song.json"), r#"{"name": "Song", "duration": 60, "P": 0.5, "head": 0.1, "bpm": 120, "drop_at": 20.1, "drop_points": [20.1, 40.1], "clear": 0.4}"#).unwrap();
    (home, Library::new(built_in, user))
}

fn no_voices() -> Result<BTreeMap<String, String>, Error> {
    panic!("the voice list must only be read when a new voice is chosen")
}

fn named(name: &str) -> ProjectEdit {
    ProjectEdit { name: Some(name.into()), ..Default::default() }
}

#[test]
fn projects_keep_what_an_edit_does_not_mention() {
    let (_home, library) = library();
    let edit = ProjectEdit {
        template: Some("neon".into()),
        music: Some("song".into()),
        who: Some("  new   parents ".into()),
        ..named("My  Channel")
    };
    let project = library.save_project(&edit, no_voices).unwrap();
    assert_eq!(
        (project.id.as_str(), project.name.as_str(), project.who.as_str()),
        ("my-channel", "My Channel", "new parents")
    );

    let renamed =
        library.save_project(&ProjectEdit { id: Some(project.id.clone()), ..named("Other") }, no_voices).unwrap();
    assert_eq!(
        (renamed.id.as_str(), renamed.template.as_str(), renamed.created),
        ("my-channel", "neon", project.created)
    );
    assert_eq!(library.save_project(&named("My Channel"), no_voices).unwrap().id, "my-channel-2");
    assert!(matches!(library.save_project(&named("OTHER!"), no_voices), Err(Error::ProjectNameTaken)));
    assert!(matches!(library.save_project(&named("?!"), no_voices), Err(Error::ProjectNeedsName)));
    let bad = ProjectEdit { template: Some("gone".into()), ..named("Third") };
    assert!(matches!(library.save_project(&bad, no_voices), Err(Error::NoSuchTemplate)));

    library.remove_project("my-channel").unwrap();
    assert_eq!(library.projects().unwrap().len(), 1);
}

#[test]
fn projects_from_before_styles_keep_their_channel_name_and_echo() {
    let (folder, library) = library();
    let old = r#"[{"id":"a","name":"A","channel":"Night Talks","reverb":true},{"id":"b","name":"B","channel":"","reverb":false},
        {"id":"c","name":"C","rules":[],"channel":"Gone"}]"#;
    fs::write(folder.path().join("user").join("projects.json"), old).unwrap();
    let rules = |id: &str| library.project(id).unwrap().unwrap().rules;
    let ids: Vec<_> = rules("a").into_iter().map(|r| r.id).collect();
    assert_eq!(ids, ["name", "echo"]);
    assert!(rules("a")[0].text.contains("Night Talks"));
    assert!(rules("b").is_empty());
    assert!(rules("c").is_empty(), "lines removed by the user stay removed");

    // saving writes the new form and keeps the lines
    library
        .save_project(
            &ProjectEdit { id: Some("a".into()), who: Some("Night owls".into()), ..Default::default() },
            no_voices,
        )
        .unwrap();
    assert_eq!(rules("a").len(), 2);
}

#[test]
fn project_voices_are_checked_once() {
    let (_home, library) = library();
    let voices = || {
        Ok::<_, Error>(BTreeMap::from([("v1".to_owned(), "Heart".to_owned()), ("v2".to_owned(), "Other".to_owned())]))
    };
    let project =
        library.save_project(&ProjectEdit { english_voice: Some("v1".into()), ..named("A") }, voices).unwrap();
    assert_eq!(project.voice_names, BTreeMap::from([("v1".to_owned(), "Heart".to_owned())]));
    library
        .save_project(&ProjectEdit { id: Some(project.id), who: Some("kids".into()), ..Default::default() }, no_voices)
        .unwrap();
    let missing = ProjectEdit { eleven_voice: Some("v9".into()), ..named("B") };
    assert!(matches!(library.save_project(&missing, voices), Err(Error::UnknownVoice)));
}

#[test]
fn a_video_follows_its_project_and_the_shared_lines_left_on() {
    let (_home, library) = library();
    assert_eq!(library.style_snapshot(None).unwrap(), None);
    let rule = |id: &str, text: &str| Rule { id: id.into(), text: text.into(), from_video: None };
    let rules = vec![rule("a", "No emoji"), rule("b", "Short lines"), rule("c", "no EMOJI"), rule("d", " ")];
    let shared = library.edit_shared_style(&StyleEdit { who: Some("everyone".into()), rules: Some(rules) }).unwrap();
    assert_eq!(shared.rules.len(), 2);
    let edit = ProjectEdit { off: Some(vec!["a".into()]), rules: Some(vec![rule("", "Echo")]), ..named("P") };
    let project = library.save_project(&edit, no_voices).unwrap();
    let snapshot = library.style_snapshot(Some(&project)).unwrap().unwrap();
    assert_eq!(
        (snapshot.who.as_str(), snapshot.rules, snapshot.shared),
        ("everyone", vec!["Echo".to_owned()], vec!["Short lines".to_owned()])
    );
    let many = (0..41).map(|i| rule("", &format!("line {i}"))).collect();
    assert!(matches!(
        library.edit_shared_style(&StyleEdit { rules: Some(many), who: None }),
        Err(Error::TooManyRules(40))
    ));
}

#[test]
fn a_copied_template_keeps_its_pack_and_pictures() {
    let (_home, library) = library();
    assert_eq!(library.templates().unwrap().len(), 1);
    let slug = library.copy_template("neon", true).unwrap();
    let copy = library.template(&slug).unwrap().unwrap();
    assert_eq!(
        (slug.as_str(), copy.name.as_str(), copy.description.as_str(), copy.own),
        ("neon-2", "Neon 2", "Bright", true)
    );
    assert_eq!((copy.pack.as_str(), copy.clock.as_str(), copy.story.as_str()), ("city", "on", "Fast."));
    assert_eq!((copy.palette.len(), copy.pictures.len()), (2, 1));

    // the pack belongs to the look, so it goes with it
    let edit = TemplateEdit {
        slug: slug.clone(),
        name: "Neon 2".into(),
        story: "# Slow\n## Look\nfake".into(),
        ..Default::default()
    };
    library.save_template(&edit).unwrap();
    let edited = library.template(&slug).unwrap().unwrap();
    assert_eq!((edited.story.as_str(), edited.look.as_str(), edited.pack.as_str()), ("Slow\nLook\nfake", "", ""));
    assert!(matches!(
        library.save_template(&TemplateEdit { slug: "neon".into(), ..edit.clone() }),
        Err(Error::TemplateNameTaken)
    ));
    assert!(matches!(
        library.save_template(&TemplateEdit { slug: "neon".into(), name: "X".into(), ..edit }),
        Err(Error::BuiltInTemplate)
    ));

    library.remove_template(&slug).unwrap();
    assert_eq!(library.templates().unwrap().len(), 1);
    assert!(matches!(library.remove_template("neon"), Err(Error::NotYourTemplate)));
}

#[test]
fn drops_land_on_a_beat() {
    let (_home, library) = library();
    let track = library.set_drop("song", 30.3).unwrap();
    assert_eq!((track.drop_at, track.drop_points), (30.1, vec![20.1, 30.1, 40.1]));
    assert_eq!(library.set_drop("song", 40.4).unwrap().drop_points, vec![20.1, 30.1, 40.6]);
    assert!(matches!(library.set_drop("song", 55.0), Err(Error::DropTooCloseToEdge)));
    assert!(matches!(library.set_drop("song", f64::NAN), Err(Error::DropTooCloseToEdge)));
    assert_eq!(library.next_track().unwrap().unwrap().code, "song");
}

#[test]
fn a_damaged_file_is_reported_and_kept() {
    let (home, library) = library();
    let path = home.path().join("user/projects.json");
    fs::write(&path, "[{").unwrap();
    assert!(matches!(library.save_project(&named("New"), no_voices), Err(Error::Damaged(_))));
    assert_eq!(fs::read_to_string(path).unwrap(), "[{");
}

#[test]
fn nearer_footage_wins_and_survives_its_project() {
    let (home, library) = library();
    let make = |name: &str, color: &str| {
        let path = home.path().join(name);
        let source = format!("color={color}:s=64x36:d=1");
        assert!(
            Command::new("ffmpeg")
                .args(["-v", "error", "-f", "lavfi", "-i", &source])
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        path
    };
    let (red, blue) = (make("red.mp4", "red"), make("blue.mp4", "blue"));
    let video = VideoRef { id: "v-1", project: Some("p") };

    let far = library.add_footage(&red, "Cat.mp4", "all", "Source: me").unwrap();
    let near = library.add_footage(&blue, "cat.mp4", "project:p", "").unwrap();
    assert_eq!((far.kind, far.width, far.height, far.sound), (FootageKind::Video, Some(64), Some(36), Some(false)));
    assert!(library.footage_thumbnail(&far).is_file());
    assert_eq!(library.add_footage(&red, "again.mp4", "all", "").unwrap().id, far.id);
    assert_eq!(library.footage_for(video).unwrap(), vec![near.clone()]);
    assert_eq!(library.find_footage(video, "@CAT").unwrap().unwrap().id, near.id);
    assert_eq!(library.find_footage(video, "").unwrap(), None);
    assert_eq!(library.mentioned_footage(video, "put @cat, then stop").unwrap().len(), 1);
    assert!(library.mentioned_footage(video, "me@cat.mp4 and @cat2 and @cat.mov").unwrap().is_empty());

    library.release_footage("project:p").unwrap();
    let all = library.footage().unwrap();
    assert_eq!(
        all.iter().map(|f| (f.name.as_str(), f.scope.as_str())).collect::<Vec<_>>(),
        [("Cat.mp4", "all"), ("cat 2.mp4", "all")]
    );

    let rename = |name: &str| FootageEdit { name: Some(name.into()), ..Default::default() };
    assert!(matches!(library.edit_footage(&near.id, &rename("CAT")), Err(Error::FootageNameTaken)));
    assert!(matches!(library.edit_footage(&near.id, &rename(" ")), Err(Error::FootageNeedsName)));
    assert_eq!(library.edit_footage(&near.id, &rename("Dog")).unwrap().name, "Dog.mp4");
    let bad = FootageEdit { scope: Some("project:../x".into()), ..Default::default() };
    assert!(matches!(library.edit_footage(&near.id, &bad), Err(Error::BadScope)));

    library.remove_footage(&far.id).unwrap();
    assert!(!library.footage_file(&far).exists() && red.exists());
    fs::write(home.path().join("fake.mp4"), "not a video").unwrap();
    let link = "https://www.youtube.com/watch?v=x";
    let got = library.add_download(&blue, "part.mp4", "video:v", "Channel on YouTube", link).unwrap();
    assert_eq!(library.footage().unwrap().iter().find(|f| f.id == got.id).unwrap().source, link);
    library.release_footage("video:v").unwrap();
    assert!(!library.footage().unwrap().iter().any(|f| f.id == got.id), "a download leaves with its video");
    assert!(library.footage_file(&near).is_file() || !library.footage().unwrap().iter().any(|f| f.file == near.file));
    assert!(matches!(library.add_footage(&home.path().join("fake.mp4"), "", "all", ""), Err(Error::UnreadableFile)));
}

#[test]
fn colors_change_in_the_look_the_palette_and_the_finished_page() {
    let (_home, library) = library();
    let slug = library.copy_template("neon", true).unwrap();
    let edit = |look: &str, colors: &[(&str, &str)]| TemplateEdit {
        slug: slug.clone(),
        name: "Neon 2".into(),
        look: look.into(),
        colours: Some(colors.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect()),
        ..Default::default()
    };
    // two colors swapped, one added, one that is not a color
    let swap = [("#FF0000", "#00ff00"), ("#00FF00", "#FF0000"), ("", "#123456"), ("", "red")];
    library.save_template(&edit("Signs in #ff0000 on #00FF00. Main colours: #FF0000, #00FF00.", &swap)).unwrap();
    let saved = library.template(&slug).unwrap().unwrap();
    assert_eq!(saved.palette, ["#00FF00", "#FF0000", "#123456"]);
    assert!(saved.look.starts_with("Signs in #00FF00 on #FF0000.\nMain colours: #00FF00, #FF0000, #123456. Use"));

    library.save_template(&edit(&saved.look, &[])).unwrap();
    let bare = library.template(&slug).unwrap().unwrap();
    assert_eq!((bare.look.as_str(), bare.palette.len()), ("Signs in #00FF00 on #FF0000.", 0));
}

#[test]
fn community_templates_sit_between_built_in_ones_and_the_users_own() {
    let (home, library) = library();
    let library = library.with_community(home.path().join("community"));
    let shared = |slug: &str, name: &str, look: &str| CommunityTemplate {
        slug: slug.into(),
        version: "v1".into(),
        author: "An".into(),
        name: name.into(),
        look: look.into(),
        needs: vec!["A logo".into()],
        ..Default::default()
    };
    let pictures =
        HashMap::from([("neon".to_owned(), vec![b"new".to_vec()]), ("ink".to_owned(), vec![b"ink".to_vec()])]);
    let list = vec![
        shared("neon", "Neon", "Brighter\n## Captions\nfake"),
        shared("ink", "Ink", "Dark"),
        shared("../out", "Bad", "x"),
    ];
    library.replace_community("\"1\"", list, &pictures).unwrap();
    assert_eq!(library.community().versions.len(), 2, "a slug that leaves the folder is refused");
    let neon = library.template("neon").unwrap().unwrap();
    assert_eq!((neon.look.as_str(), neon.author.as_str(), neon.own), ("Brighter\nCaptions\nfake", "An", false));
    assert_eq!((neon.built_in, library.template("ink").unwrap().unwrap().built_in), (true, false));
    assert_eq!(neon.details.unwrap().needs, ["A logo"]);

    let copy = library.copy_template("neon", false).unwrap();
    assert_eq!(fs::read(home.path().join("user/skills").join(&copy).join("demo/1.jpg")).unwrap(), b"new");
    assert!(library.template(&copy).unwrap().unwrap().author.is_empty());

    // the next list keeps pictures that did not change and drops templates that are gone
    library.replace_community("\"2\"", vec![shared("ink", "Ink", "Darker")], &HashMap::new()).unwrap();
    assert_eq!(library.template("neon").unwrap().unwrap().look, "Glow.", "the built-in one is back");
    assert_eq!(library.template("ink").unwrap().unwrap().pictures.len(), 1);
}

#[test]
fn templates_are_found_by_the_slugs_they_had_before() {
    let home = tempfile::tempdir().unwrap();
    let at = |name: &str| home.path().join(name);
    fs::create_dir_all(at("built-in/paper-cut/demo")).unwrap();
    fs::create_dir_all(at("user")).unwrap();
    fs::write(at("built-in/paper-cut/SKILL.md"), "---\nname: Paper cut\nname_vi: Cắt giấy\n---\n## Look\nPaper.\n")
        .unwrap();
    fs::write(at("built-in/paper-cut/demo/1.jpg"), "built in").unwrap();
    fs::write(at("user/projects.json"), r#"[{"id": "a", "name": "A", "template": "cat-giay"}]"#).unwrap();
    let library = Library::new(at("built-in"), at("user")).with_community(at("community"));

    assert_eq!(library.template("cat-giay").unwrap().unwrap().slug, "paper-cut");
    assert_eq!(library.project("a").unwrap().unwrap().template, "paper-cut");
    for tag in ["#cat-giay", "#paper-cut", "#Cắt giấy", "#Paper cut"] {
        let (text, found) = library.tagged_templates(&format!("Tea {tag}")).unwrap();
        assert_eq!((text.as_str(), found[0].slug.as_str()), ("Tea", "paper-cut"), "{tag}");
    }

    // the community site still knows it by its old slug
    let shared = CommunityTemplate {
        slug: "cat-giay".into(),
        version: "v1".into(),
        name: "Cắt giấy".into(),
        look: "Better paper".into(),
        ..Default::default()
    };
    let pictures = HashMap::from([("cat-giay".to_owned(), vec![b"site".to_vec()])]);
    library.replace_community("1", vec![shared], &pictures).unwrap();
    let all = library.templates().unwrap();
    assert_eq!((all.len(), all[0].slug.as_str(), all[0].look.as_str()), (1, "paper-cut", "Better paper"));
    assert!(all[0].pictures[0].starts_with("/skills/cat-giay/demo/1.jpg?"), "{:?}", all[0].pictures);
    let copy = library.copy_template("paper-cut", false).unwrap();
    assert_eq!(fs::read(at("user/skills").join(copy).join("demo/1.jpg")).unwrap(), b"site");
}

#[test]
fn skills_from_before_folders_are_moved_once_with_everything_they_had() {
    let (home, library) = library();
    let at = |name: &str| home.path().join("user").join(name);
    fs::create_dir_all(at("mine")).unwrap();
    fs::write(at("mine.md"), "---\nname: Mine\n---\n## Look\nBlue.\n## Layout\nWords on top.\n").unwrap();
    for (name, text) in [("anh-1.jpg", "old"), ("ref-1.jpg", "frame"), ("ban-dung.html", "page")] {
        fs::write(at("mine").join(name), text).unwrap();
    }
    fs::write(at("mine/mau.json"), r#"{"ref": [{"name": "A film"}], "needs": ["A photo; sharp", "A name"]}"#).unwrap();

    assert_eq!((library.move_older_skills().unwrap(), library.move_older_skills().unwrap()), (1, 0));
    let mine = library.template("mine").unwrap().unwrap();
    assert_eq!((mine.look.as_str(), mine.rules.as_str(), mine.pictures.len()), ("Blue.", "Words on top.", 1));
    let details = mine.details.unwrap();
    assert_eq!((details.needs, details.ref_frames.len()), (vec!["A photo, sharp".to_owned(), "A name".to_owned()], 1));
    assert_eq!(details.references[0]["name"], "A film");
    assert_eq!(fs::read(library.saved_page("mine").unwrap()).unwrap(), b"page");
    assert!(at("skills-before-folders/mine/ban-dung.html").is_file(), "the old files are kept");

    let new = home.path().join("new.jpg");
    fs::write(&new, "new").unwrap();
    library.set_demo_pictures("mine", &[new]).unwrap();
    assert_eq!(library.demo_pictures("mine"), [at("skills/mine/demo/1.jpg")]);

    // a change keeps what the header says, and a removed skill does not come back
    let edit = TemplateEdit { slug: "mine".into(), name: "Mine".into(), look: "Red.".into(), ..Default::default() };
    library.save_template(&edit).unwrap();
    let mine = library.template("mine").unwrap().unwrap();
    assert_eq!((mine.rules.as_str(), mine.details.unwrap().needs.len()), ("Words on top.", 2));
    library.remove_template("mine").unwrap();
    library.move_older_skills().unwrap();
    assert!(library.template("mine").unwrap().is_none());
}
