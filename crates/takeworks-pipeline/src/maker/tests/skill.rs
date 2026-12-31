//! The fake agent verifies routing and template propagation, not language comprehension.
use super::Studio;
use crate::{Error, State, TemplateJobs, TemplateWork};
use std::time::Duration;

const URL: &str = "https://www.youtube.com/shorts/VBWMmRE6gH8";
const FIRST: &str = "https://www.youtube.com/shorts/VBWMmRE6gH8 hãy học style làm video valorant của video này";

#[tokio::test]
async fn learning_does_not_create_or_change_a_video() {
    let studio = Studio::open();
    let desk = &studio.desk;
    studio.rule("Choose the chat output", r#"{"tool":"learn_skill","source":"original"}"#, "");
    for request in [
        FIRST.to_owned(),
        format!("extract video này thành skill {URL}"),
        format!("lấy video này làm template {URL}"),
        format!("make a skill from this video {URL}"),
        format!("lấy phong cách video này để dùng cho các video sau {URL}"),
        format!("copy style của video này {URL}"),
        format!("clone this style {URL}"),
        format!("sao chép phong cách này {URL}"),
    ] {
        let tool = desk.chat_output(&request, "").await;
        assert_eq!(tool["learn_skill"], true);
        assert_eq!(tool["url"], URL);
        assert_eq!(tool["idea"], "");
        assert!(desk.productions.list().is_empty());
    }
    assert_eq!(desk.chat_output("làm theo mẫu này cho mấy video sau", "").await["learn_skill"], true);
    let missing = desk.chat_output("learn a skill", "").await;
    assert!(missing["url"].is_null() && missing["video"].is_null());
    let maker = studio
        .new_video(|v| {
            v.idea = FIRST.into();
            v.is_paused = true;
        })
        .await;
    let before = maker.video();
    let tool = desk
        .chat_output("tôi yêu cầu bạn học phong cách làm của video mẫu thôi chứ không có kêu làm ra video", &before.id)
        .await;
    assert_eq!(tool["url"], URL);
    studio.rule("Choose the chat output", r#"{"tool":"learn_skill","source":"current"}"#, "");
    let current = desk.chat_output("make a skill from the open video", &before.id).await;
    assert_eq!(current["video"], before.id);
    assert!(current["url"].is_null());
    assert_eq!(serde_json::to_value(maker.video()).unwrap(), serde_json::to_value(before).unwrap());
}

#[tokio::test]
async fn ordinary_requests_skip_the_agent_and_uncertain_ones_can_fall_through() {
    let studio = Studio::open();
    let desk = &studio.desk;
    let asked = studio.rule("Choose the chat output", r#"{"tool":"video"}"#, "");
    for text in [
        format!("làm video giống video này {URL}"),
        "làm video bằng #Name".into(),
        "làm video về núi lửa".into(),
        "make a 30 second video about coffee".into(),
    ] {
        assert!(desk.chat_output(&text, "").await.is_null());
    }
    assert!(!asked.exists());
    assert!(desk.chat_output("làm video về cách học kỹ năng mới", "").await.is_null());
    assert!(asked.exists());
    studio.rule("Choose the chat output", "no answer", "");
    assert!(desk.chat_output("use this skill to make a video", "").await.is_null());
    assert!(desk.chat_output("làm video về cách học kỹ năng mới", "").await.is_null());
    assert!(desk.chat_output("make a video in the style of a news report", "").await.is_null());
    for text in [
        FIRST,
        "lấy phong cách video này để dùng cho các video sau",
        "copy style của video này",
        "clone this style",
        "sao chép phong cách này",
        "làm theo mẫu này cho mấy video sau",
        "make a skill from this video",
        "extract video này thành skill",
        "lấy video này làm template",
        "chỉ học phong cách này không làm video",
        "tôi yêu cầu bạn học phong cách làm của video mẫu thôi chứ không có kêu làm ra video",
    ] {
        let failure = desk.chat_output(text, "").await;
        assert!(failure["error"].is_string(), "{text}");
    }
    studio.rule("Choose the chat output", r#"{"tool":"both"}"#, "");
    assert!(desk.chat_output("make a skill from this", "").await["error"].is_string());
    assert!(desk.productions.list().is_empty());
}

#[tokio::test]
async fn both_keeps_the_video_brief_and_the_next_video_uses_the_saved_skill() {
    let studio = Studio::open();
    let desk = &studio.desk;
    studio.rule("Choose the chat output", r#"{"tool":"both","idea":"Explain ice"}"#, "");
    let tool = desk.chat_output("Learn this style and make a video about ice", "").await;
    assert_eq!(tool["idea"], "Explain ice");
    assert!(desk.productions.list().is_empty());
    let file = studio.path("example.mp4");
    assert!(
        std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=s=320x180:r=25:d=8", "-pix_fmt", "yuv420p"])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let story = "Begin with a riddle";
    let look = "Torn paper over a dark background. Each new scene slides up, with bold white type at the bottom.";
    studio.rule(
        "Study a reference video",
        &serde_json::json!({"name":"Paper Cuts","story":story,"look":look}).to_string(),
        "",
    );
    let jobs = TemplateJobs::default();
    let work = || TemplateWork::LearnFile { file: file.clone(), name: "example".into(), folder: None };
    jobs.start(desk.clone(), work()).unwrap();
    assert!(matches!(jobs.start(desk.clone(), work()), Err(Error::Busy)));
    tokio::time::timeout(Duration::from_secs(60), async {
        while jobs.progress()[0].state == State::Running {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    let job = &jobs.progress()[0];
    assert_eq!(job.state, State::Done, "{}", job.error);
    let saved = desk.library.template(job.slug.as_deref().unwrap()).unwrap().unwrap();
    assert!(!saved.details.unwrap().ref_frames.is_empty());
    assert!(desk.productions.list().is_empty());
    let video = studio
        .new_video(|v| {
            v.idea = format!("#Paper Cuts {}", tool["idea"].as_str().unwrap());
            v.is_paused = true;
        })
        .await
        .video();
    assert_eq!(video.templates[0].story, story);
    assert_eq!(video.templates[0].look, look);
}
