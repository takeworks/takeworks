use std::{fs, time::Duration};

use image::{Rgb, RgbImage};
use serde_json::json;
use takeworks_programs::{Run, arguments};

use super::*;
use crate::testing::{desk, program};

struct Office {
    home: tempfile::TempDir,
    desk: Arc<Desk>,
    jobs: TemplateJobs,
}

impl Office {
    /// An agent that answers with the file `answer` and keeps what it was asked, and a camera that shows `shot.jpg`.
    fn open() -> Self {
        let home = tempfile::tempdir().unwrap();
        let at = |name: &str| home.path().join(name);
        let desk = desk(home.path());
        let root = home.path().display();
        program(
            &at("bin/codex"),
            &format!(
                "[ \"$1\" = app-server ] && exit 1\ncat > {root}/asked\n[ -f {root}/slow ] && sleep 30\n. {root}/act\ncat {root}/answer"
            ),
        );
        program(&at("tools/mac/recorder"), &format!("mkdir -p \"$3\"; cp {root}/shot.jpg \"$3/s-m00.jpg\""));
        fs::write(at("act"), "").unwrap();
        Self { desk: Arc::new(desk), jobs: TemplateJobs::default(), home }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }

    fn answers(&self, text: &str) {
        let line = json!({"type": "item.completed", "item": {"type": "agent_message", "text": text}});
        fs::write(self.path("answer"), format!("{line}\n{}\n", json!({"type": "turn.completed"}))).unwrap();
    }

    fn start(&self, work: TemplateWork) -> Result<()> {
        self.jobs.start(self.desk.clone(), work)
    }

    async fn finish(&self) -> Progress {
        for _ in 0..1000 {
            if let Some(job) = self.jobs.progress().into_iter().find(|job| job.state != State::Running) {
                return job;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the job never ended: {:?}", self.jobs.progress());
    }

    /// A finished video with three scenes.
    fn add_video(&self, id: &str) {
        let folder = self.path("videos").join(id);
        fs::create_dir_all(folder.join("shots")).unwrap();
        fs::create_dir_all(folder.join("web")).unwrap();
        for i in 0..3 {
            picture(&folder.join(format!("shots/{i}.jpg")), 180, 320);
        }
        fs::write(folder.join("web/index.html"), "<p>the page</p>").unwrap();
        let scene = |i: i32| json!({"name": "S", "a": i, "b": i + 1, "picture": format!("/p/x/shots/{i}.jpg")});
        let video =
            json!({"name": "Tea", "scenes": [scene(0), scene(1), scene(2)], "steps": {"check": {"st": "done"}}});
        fs::write(folder.join("app.json"), video.to_string()).unwrap();
    }
}

/// A picture with something in it.
fn picture(path: &Path, width: u32, height: u32) {
    let shade = |x| if x < width / 2 { 20 } else { 230 };
    RgbImage::from_fn(width, height, |x, _| Rgb([shade(x), 90, 40])).save(path).unwrap();
}

#[tokio::test]
async fn a_template_is_learned_from_a_file() {
    let office = Office::open();
    let folder = tempfile::tempdir().unwrap();
    let (file, upload) = (folder.path().join("a.mp4"), folder.path().to_owned());
    let source = arguments!["-f", "lavfi", "-i", "testsrc=s=180x320:d=5:r=12", "-pix_fmt", "yuv420p", &file];
    Run::ffmpeg(source).wait(&Default::default()).unwrap();
    office
        .answers(&json!({"name": "Test Card", "look": "bars ".repeat(30), "story": "Slowly", "needs": []}).to_string());
    office.start(TemplateWork::LearnFile { file, name: "My <clip>".into(), folder: Some(folder) }).unwrap();
    // one at a time
    assert!(matches!(office.start(TemplateWork::LearnVideo("none".into())), Err(Error::NotExported)));
    office.add_video("v");
    fs::write(office.path("videos/v/v.mp4"), "").unwrap();
    assert!(matches!(office.start(TemplateWork::LearnVideo("v".into())), Err(Error::Busy)));

    let done = office.finish().await;
    assert_eq!((done.state, done.kind, done.slug.as_deref()), (State::Done, "learn", Some("test-card")), "{done:?}");
    let template = office.desk.library.template("test-card").unwrap().unwrap();
    let details = template.details.unwrap();
    assert_eq!(details.references[0]["aspect"], "180x320");
    assert_eq!((details.references[0]["name"].as_str(), details.ref_frames.len()), (Some("My <clip>"), 6));
    assert!(!template.palette.is_empty() && template.palette.len() <= 6);
    assert!(fs::read_to_string(office.path("asked")).unwrap().contains("<title>My  clip></title>"));
    // nothing temporary stays
    assert!(!upload.exists());
    assert_eq!(fs::read_dir(office.path("library/.work")).unwrap().count(), 0);
}

#[tokio::test]
async fn a_new_template_is_reviewed_and_a_job_can_be_stopped() {
    let office = Office::open();
    let review = |video: &str| TemplateWork::Review {
        video: video.into(),
        slug: String::new(),
        look: "Flat. Main colours: #112233.".into(),
        story: String::new(),
        agent: None,
    };
    assert!(matches!(office.start(review("v")), Err(Error::NotFinished)));
    office.add_video("v");
    office.answers(
        &json!({"name": "Tea", "description": "d", "look": "flat — bold ".repeat(9), "story": "s"}).to_string(),
    );
    office.start(review("v")).unwrap();
    let done = office.finish().await;
    let result = done.result.unwrap();
    assert!(result.look.starts_with("flat, bold flat, bold"), "{}", result.look);
    let asked = fs::read_to_string(office.path("asked")).unwrap();
    assert!(asked.contains("<draft_look>\nFlat.\n</draft_look>") && asked.contains("(none)"), "{asked}");

    office.answers("I would rather not");
    office.start(review("v")).unwrap();
    assert_eq!(office.finish().await.error, "The agent couldn’t rewrite it. Try again");

    fs::write(office.path("slow"), "").unwrap();
    office.start(review("v")).unwrap();
    let id = office.jobs.progress()[0].id.clone();
    office.jobs.stop("another");
    assert_eq!(office.jobs.progress().len(), 1);
    office.jobs.stop(&id);
    assert!(office.jobs.progress().is_empty());
}

#[tokio::test]
async fn demo_pictures_are_drawn_for_own_templates() {
    let office = Office::open();
    fs::create_dir_all(office.path("library/skills/clay")).unwrap();
    fs::write(office.path("library/skills/clay/SKILL.md"), "---\nname: Clay\n---\n## Look\nsoft clay\n").unwrap();
    assert!(matches!(office.start(TemplateWork::Demo("gone".into())), Err(Error::NotYourTemplate)));
    let page =
        r#"<section class=\"clip\"></section><section class=\"a clip\"></section><section class=\"clip\"></section>"#;
    fs::write(office.path("act"), format!("printf '{}' > demo.html", page.replace("\\\"", "\""))).unwrap();
    office.answers("Done.");
    picture(&office.path("shot.jpg"), 90, 160);
    office.start(TemplateWork::Demo("clay".into())).unwrap();
    let done = office.finish().await;
    assert_eq!((done.state, done.slug.as_deref()), (State::Done, Some("clay")), "{done:?}");
    assert_eq!(office.desk.library.template("clay").unwrap().unwrap().pictures.len(), 3);

    // an empty picture is not a demo
    RgbImage::new(90, 160).save(office.path("shot.jpg")).unwrap();
    office.start(TemplateWork::Demo("clay".into())).unwrap();
    assert_eq!(office.finish().await.error, "The agent couldn’t draw the demo frames. Try again");
}
