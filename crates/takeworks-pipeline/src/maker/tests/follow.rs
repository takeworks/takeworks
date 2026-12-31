//! A screen recording that follows its clicks, from the list beside its file to the file at the end.

use super::*;

#[tokio::test]
async fn a_recording_follows_its_clicks_in_every_frame() {
    let studio = Studio::open();
    let id = footage(&studio, "screen.mp4", "-f lavfi -i testsrc2=s=1280x720:r=30:d=4 -c:v libx264");
    let recording = studio.desk.library.footage().unwrap().into_iter().find(|footage| footage.id == id).unwrap();
    let mut list = studio.desk.library.footage_file(&recording).into_os_string();
    list.push(".clicks.json");
    fs::write(list, r#"[{"time": 1.0, "x": 0.9, "y": 0.2}]"#).unwrap();
    let maker = studio.desk.create_by_hand(ByHand { aspect: Some("16x9".into()), ..ByHand::default() }).await.unwrap();
    let edit = async |input: Value| maker.command("timeline", &input).await;
    edit(json!({"do": "use", "footage": id})).await.unwrap();
    copied(&maker).await;
    let state = |maker: &Maker| {
        let video = maker.video();
        let timeline = video.timeline.known().unwrap();
        (timeline.media[0].clicks.len(), timeline.items[0].clone())
    };
    let before = state(&maker);
    assert_eq!((before.0, before.1.keys.is_empty()), (1, true));

    // an edit that hangs is worse than one that fails
    let follow =
        json!({"do": "edit", "commands": [{"do": "follow_clicks", "ids": [before.1.id], "strength": "medium"}]});
    tokio::time::timeout(Duration::from_secs(20), edit(follow)).await.expect("it answers").unwrap();
    let wide = state(&maker).1;
    assert!(wide.follows.is_some() && !wide.keys.is_empty());
    edit(json!({"do": "undo"})).await.unwrap();
    assert_eq!(state(&maker), before, "one step");
    edit(json!({"do": "redo"})).await.unwrap();
    assert_eq!(state(&maker).1, wide);

    // the other way up the whole height is seen, and it is still covered
    let maker = maker.change_frame("9x16").await.unwrap();
    let tall = state(&maker).1;
    assert!(tall.follows.is_some() && tall.keys != wide.keys);
    maker.command("export", &json!({})).await.unwrap();
    assert_eq!(studio.finish(&maker).await.error, None);
    assert!((length_of(&maker.file()) - 4.0).abs() < 0.05);
    assert!(colour(&maker.file(), 60) != [0, 0, 0]);
}
