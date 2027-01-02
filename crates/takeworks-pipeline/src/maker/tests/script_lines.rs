//! The words the person gives: lines used exactly as written, a target length for a silent video, and a new script
//! sent while the pictures are being drawn.

use super::*;

#[tokio::test]
async fn lines_given_with_the_video_are_kept_exactly() {
    let studio = Studio::open();
    let lines = vec!["Fast cuts".to_owned(), "No watermark".to_owned(), "One click export".to_owned()];
    let maker = studio.new_video(|new| new.script = Some(lines.clone())).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.script, lines, "each line exactly as written, even without a period");
    assert!(video.silent);
}

#[tokio::test]
async fn a_silent_video_takes_the_length_it_is_given() {
    let studio = Studio::open();
    let maker = studio
        .new_video(|new| {
            new.script = Some(vec!["One line.".into(), "Two line.".into(), "Three line.".into()]);
            new.seconds = Some(36.0);
        })
        .await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.duration, 36.0, "the voice track, the music, the page and the export share one length");
    let file = maker.file();
    let seconds = takeworks_library::probe(&file).seconds;
    assert!((seconds - 36.0).abs() < 0.6, "the exported file runs {seconds} seconds");
}

#[tokio::test]
async fn an_answer_without_a_title_is_asked_for_once_more() {
    let studio = Studio::open();
    studio.rule("first line", "Only a title with no narration line under it", "");
    let good = studio.rule("The first line must be the video title", "A title\nWake up. Move fast.", "");
    let maker = studio.new_video(|_| ()).await;
    let video = studio.finish(&maker).await;
    assert!(
        !fs::read_to_string(&good).map(|s| s.is_empty()).unwrap_or(true),
        "the writer was asked once more, telling what was missing"
    );
    assert_eq!(video.script, ["Wake up.", "Move fast."]);
    assert!(video.error.is_none(), "{:?}", video.error);
}

#[tokio::test]
async fn a_script_change_while_drawing_stops_the_build_and_starts_again_with_the_new_lines() {
    let studio = Studio::open();
    // drawing takes a moment, so a message can come in while the pictures are being drawn
    studio.rule("index.html", "I drew a glass.", &format!("sleep 2; echo '{PAGE}' > \"$web/index.html\""));
    studio.rule(
        "The person just wrote",
        r#"{"answer":"I will use your new lines.","edit_script":"use these lines"}"#,
        "",
    );
    let maker = studio.new_video(|_| ()).await;
    for _ in 0..500 {
        if maker.production.read(|video| video.current == Some(StepName::Visuals)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(maker.production.read(|video| video.current), Some(StepName::Visuals), "drawing has begun");
    send(&maker, "message", json!({"text": "Use these lines:\n- New line one.\n- New line two."})).await;
    let mut video = maker.video();
    for _ in 0..1500 {
        video = maker.video();
        if video.steps.is_done(StepName::Export) || video.error.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(video.script, ["New line one.", "New line two."], "the new lines replaced the old script");
    assert!(video.error.is_none(), "{:?}", video.error);
    assert!(video.steps.is_done(StepName::Export), "the build went on to the end: {:?}", video.steps);
}
