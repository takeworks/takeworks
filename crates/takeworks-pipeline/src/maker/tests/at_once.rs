//! Two at once on one video: two windows, a change during an export, a window that did not hear of a change yet.

use super::*;

/// A video made by hand with one red clip of so many seconds.
async fn one_clip(studio: &Studio, seconds: u32) -> Maker {
    let red = footage(studio, "red.mp4", &format!("-f lavfi -i color=red:s=640x360:r=30:d={seconds}"));
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    send(&maker, "timeline", json!({"do": "use", "footage": red})).await;
    copied(&maker).await;
    maker
}

fn first_scene(maker: &Maker) -> Value {
    maker.view()["timeline"]["items"][0]["id"].clone()
}

/// Waits until the export has taken what is on the timeline.
async fn export_begins(maker: &Maker) {
    until(|| {
        maker.production.read(|video| {
            let jobs = video.steps.0.get(&StepName::Export).map(|step| step.jobs.as_slice()).unwrap_or_default();
            video.current == Some(StepName::Export) && jobs.iter().any(|(line, _)| line.starts_with("Mixing"))
        })
    })
    .await;
}

#[tokio::test]
async fn a_change_during_the_export_asks_for_another_file() {
    let studio = Studio::open();
    let maker = one_clip(&studio, 8).await;
    send(&maker, "export", json!({})).await;
    export_begins(&maker).await;
    let trim = json!({"do": "edit", "commands": [{"do": "trim", "id": "i2", "from": 0, "length": 60}]});
    send(&maker, "timeline", trim).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.error.as_deref(), video.duration), (None, 2.0));
    assert!((length_of(&maker.file()) - 8.0).abs() < 0.1, "the file is what it was when the export began");
    assert!(!video.steps.is_done(StepName::Export) && !maker.is_exported(), "and it does not show the video");

    send(&maker, "export", json!({})).await;
    let video = studio.finish(&maker).await;
    assert!(video.steps.is_done(StepName::Export) && (length_of(&maker.file()) - 2.0).abs() < 0.1);
}

#[tokio::test]
async fn a_cut_during_the_export_of_drawn_scenes_asks_for_another_file() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let ice = first_scene(&maker);
    send(&maker, "timeline", json!({"do": "edit", "commands": [{"do": "set", "ids": [ice], "volume": 0.5}]})).await;
    send(&maker, "export", json!({})).await;
    export_begins(&maker).await;
    send(&maker, "timeline", json!({"do": "edit", "commands": [{"do": "delete", "ids": [ice]}]})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(!video.steps.is_done(StepName::Export) && video.mp4.is_none(), "{:?}", video.mp4);
}

#[tokio::test]
async fn two_windows_open_the_timeline_at_the_same_moment() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let begin = json!({"do": "begin"});
    let all = futures_util::future::join_all((0..4).map(|_| maker.command("timeline", &begin))).await;
    assert!(all.iter().all(Result::is_ok), "{all:?}");
    let sound = maker.production.folder().join("build/clip-page-sound.wav");
    assert!((length_of(&sound) - maker.video().duration).abs() < 0.2);
}

#[tokio::test]
async fn two_windows_choose_the_same_frame_at_the_same_moment() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let (one, other) = tokio::join!(maker.change_frame("16x9"), maker.change_frame("16x9"));
    assert_eq!(one.unwrap().production.id(), other.unwrap().production.id(), "one video, not two");
}

#[tokio::test]
async fn another_frame_does_not_inherit_what_was_undone() {
    let studio = Studio::open();
    let maker = drawn_in_two_scenes(&studio).await;
    let ice = first_scene(&maker);
    send(&maker, "timeline", json!({"do": "edit", "commands": [{"do": "delete", "ids": [ice]}]})).await;
    assert_eq!(maker.history_counts(), (1, 0));
    let wide = maker.change_frame("16x9").await.unwrap();
    assert_eq!(wide.history_counts(), (0, 0));
}

#[tokio::test]
async fn hand_edits_of_two_windows_are_both_kept() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    let edit = |id: &str, x: i32| json!({"i": id, "k": "text", "p": ["body", 0], "g": "P", "label": "x", "x": x});
    let there = |maker: &Maker| {
        let edits = maker.video().manual_edits;
        edits
            .iter()
            .map(|edit| (edit.id.clone(), edit.x.as_ref().and_then(serde_json::Number::as_i64)))
            .collect::<Vec<_>>()
    };
    let is = |list: &[(&str, i64)]| list.iter().map(|(id, x)| ((*id).to_owned(), Some(*x))).collect::<Vec<_>>();
    send(&maker, "edits", json!({"edits": [edit("m1", 1), edit("m2", 2)], "base": []})).await;
    // both windows show m1 and m2. One moves m1 and adds m3, the other takes m2 away and adds m4
    let base = json!([edit("m1", 1), edit("m2", 2)]);
    send(&maker, "edits", json!({"edits": [edit("m1", 10), edit("m2", 2), edit("m3", 3)], "base": base})).await;
    send(&maker, "edits", json!({"edits": [edit("m1", 1), edit("m4", 4)], "base": base})).await;
    assert_eq!(there(&maker), is(&[("m1", 10), ("m4", 4), ("m3", 3)]));
    // of the same thing the last one stays
    send(&maker, "edits", json!({"edits": [edit("m1", 7), edit("m2", 2)], "base": base})).await;
    assert_eq!(there(&maker), is(&[("m1", 7), ("m4", 4), ("m3", 3)]));
    // without a base the list is all there is, as before
    send(&maker, "edits", json!({"edits": [edit("m9", 9)]})).await;
    assert_eq!(there(&maker), is(&[("m9", 9)]));
}

#[tokio::test]
async fn a_script_from_a_window_that_is_behind_does_not_win() {
    let studio = Studio::open();
    let maker = studio.new_video(|new| new.is_automatic = false).await;
    let old = studio.finish(&maker).await.script;
    let changed = |at: usize, words: &str| {
        let mut lines = old.clone();
        words.clone_into(&mut lines[at]);
        lines
    };
    maker.production.change(|video| video.waiting = Some(Waiting::Script));
    send(&maker, "script", json!({"script": changed(0, "Ice floats."), "base": old})).await;
    let late = maker.command("script", &json!({"script": changed(1, "It is light."), "base": old})).await;
    assert!(late.unwrap_err().to_string().contains("changed in the meantime"));
    assert_eq!(maker.video().script, changed(0, "Ice floats."));
}

#[tokio::test]
async fn words_are_not_cut_from_a_timeline_that_moved() {
    let studio = Studio::open();
    let maker = one_clip(&studio, 4).await;
    let base = maker.video().timeline.known().unwrap().revision;
    let cut =
        json!({"do": "edit", "base": base, "commands": [{"do": "cut_words", "ranges": [{"start": 30, "end": 60}]}]});
    send(&maker, "timeline", cut.clone()).await;
    // the second press was made for the same picture
    assert!(maker.command("timeline", &cut).await.unwrap_err().to_string().contains("changed in the meantime"));
    assert_eq!(maker.video().duration, 3.0);
}

#[tokio::test]
async fn a_form_sent_twice_builds_what_it_says() {
    let studio = Studio::open();
    copy_memory_wall_skill(studio.home.path());
    let ids = add_six_dated_photos(&studio);
    let values =
        |title: &str| json!({"tiles": ids, "title": title, "frame": "9x16", "length": 10}).as_object().unwrap().clone();
    let new = FillIn { skill: "memory-wall".into(), values: values("First"), project: None, title: None };
    let maker = studio.desk.create_fill_in(new).await.unwrap();
    studio.finish(&maker).await;
    let [second, third] = ["Second", "Third"].map(|title| json!({"values": values(title)}));
    let (one, other) = tokio::join!(maker.command("fill_in", &second), maker.command("fill_in", &third));
    assert!(one.is_ok() != other.is_ok(), "one of them hears that it was not done");
    studio.finish(&maker).await;
    let shown = fs::read_to_string(maker.production.web().join("index.html")).unwrap();
    let title = maker.fill_in_values().unwrap().unwrap()["title"].as_str().unwrap().to_owned();
    assert!(shown.contains(&format!("\"{title}\"")), "the form says {title}, the page something else");
}
