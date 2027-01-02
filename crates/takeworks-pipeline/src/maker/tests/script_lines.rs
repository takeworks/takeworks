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

#[tokio::test]
async fn a_brand_puts_its_files_next_to_the_page_and_asks_once_about_what_is_missing() {
    use takeworks_library::{Brand, BrandColor, BrandFile, BrandFont};
    let studio = Studio::open();
    let edit = takeworks_library::ProjectEdit { name: Some("p1".into()), ..Default::default() };
    let project =
        studio.desk.library.save_project(&edit, || Ok::<_, takeworks_library::Error>(Default::default())).unwrap();
    let folder = studio.path(&format!("library/brand/{}", project.id));
    fs::create_dir_all(folder.join("files")).unwrap();
    let svg = "<svg viewBox=\"0 0 10 10\"><path d=\"M0 0h10v10H0z\"/></svg>";
    fs::write(folder.join("files/a.svg"), svg).unwrap();
    fs::write(folder.join("files/b.ttf"), b"font bytes").unwrap();
    let brand = Brand {
        logo_light: Some(BrandFile { name: "logo-light.svg".into(), file: "a.svg".into(), size: svg.len() as u64 }),
        fonts: vec![BrandFont {
            file: BrandFile { name: "Acme Sans.ttf".into(), file: "b.ttf".into(), size: 10 },
            role: "headline".into(),
            family: "Acme Sans".into(),
        }],
        colors: vec![BrandColor { name: "Navy".into(), value: "#0B1F3A".into(), role: "background".into() }],
        rules: vec!["never mirror the logo".into()],
        ..Brand::default()
    };
    fs::write(folder.join("brand.json"), serde_json::to_string(&brand).unwrap()).unwrap();
    let maker = studio
        .new_video(|new| {
            new.idea = "A promo with our logo in the font Missing Type".into();
            new.project = Some(project.id.clone());
        })
        .await;
    let video = studio.finish(&maker).await;
    assert!(video.error.is_none(), "{:?}", video.error);
    // the real files are next to the page, under the names the prompt speaks of
    let web = maker.production.folder().join("web");
    assert_eq!(fs::read_to_string(web.join("brand/logo-light.svg")).unwrap(), svg);
    assert_eq!(fs::read(web.join("brand/Acme Sans.ttf")).unwrap(), b"font bytes");
    // the drawing prompt told the agent to use them as they are
    let prompt = fs::read_to_string(studio.path("rules/003/asked")).unwrap();
    assert!(prompt.contains("brand/logo-light.svg") && prompt.contains(svg), "{prompt}");
    assert!(
        prompt.contains("@font-face { font-family: \"Acme Sans\"; src: url(\"brand/Acme Sans.ttf\"); }"),
        "{prompt}"
    );
    assert!(prompt.contains("Navy #0B1F3A (background)") && prompt.contains("never mirror the logo"), "{prompt}");
    assert!(prompt.contains("the font missing type"), "{prompt}");
    // the person was told before drawing, not after
    assert!(
        video
            .messages
            .iter()
            .any(|message| message.text.contains("the font missing type") && message.text.contains("substitute")),
        "{:?}",
        video.messages.iter().map(|m| &m.text).collect::<Vec<_>>()
    );
}
