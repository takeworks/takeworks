//! The app was killed in the middle of something. These videos are as it leaves them then.

use takeworks_timeline::Copy;

use super::*;

/// The same videos after a new start.
fn started_again(studio: &Studio, maker: &Maker) -> Maker {
    let all = crate::Productions::open(studio.desk.videos.clone(), crate::Events::default());
    studio.desk.maker(all.get(maker.production.id()).unwrap())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_steps_to_undo_are_whole_at_every_moment() {
    let studio = Studio::open();
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    let text =
        |n: usize| json!({"do": "edit", "commands": [{"do": "add_text", "start": n, "words": "word ".repeat(40)}]});
    for n in 0..30 {
        send(&maker, "timeline", text(n)).await;
    }
    let file = maker.production.folder().join("timeline-history.json");
    let is_over = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let over = is_over.clone();
    // whatever is read here is what a new start would find
    let reader = std::thread::spawn(move || {
        let mut broken = 0;
        while !over.load(std::sync::atomic::Ordering::Relaxed) {
            broken += u32::from(serde_json::from_slice::<Value>(&fs::read(&file).unwrap()).is_err());
        }
        broken
    });
    for n in 30..110 {
        send(&maker, "timeline", text(n)).await;
    }
    is_over.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(reader.join().unwrap(), 0, "times that half a file was there");
}

#[tokio::test]
async fn half_a_copy_is_made_again() {
    let studio = Studio::open();
    let red = footage(&studio, "red.mp4", "-f lavfi -i testsrc=s=640x360:r=30:d=3 -f lavfi -i sine=d=3 -c:a aac");
    let maker = studio.desk.create_by_hand(ByHand::default()).await.unwrap();
    send(&maker, "timeline", json!({"do": "use", "footage": red})).await;
    copied(&maker).await;
    maker.production.change(|video| {
        let media = &mut video.timeline.known_mut().unwrap().media[0];
        (media.copy, media.progress) = (Copy::Running, 0.4);
    });
    let (clips, build) = (maker.production.web().join("clips"), maker.production.folder().join("build"));
    let sound = build.join("clip-red-1.wav");
    fs::remove_file(clips.join("red-1.mp4")).unwrap();
    fs::write(clips.join("red-1.part.mp4"), "half").unwrap();
    fs::write(clips.join("red-1.0f0f.part.mp4"), "half").unwrap();
    fs::write(&sound, &fs::read(&sound).unwrap()[..9000]).unwrap();

    let again = started_again(&studio, &maker);
    assert!(again.command("export", &json!({})).await.is_err(), "it is not ready");
    again.start_copies();
    copied(&again).await;
    let video = again.video();
    let media = &video.timeline.known().unwrap().media[0];
    assert_eq!((media.copy, media.frames), (Copy::Ready, 90));
    assert!((length_of(&sound) - 3.0).abs() < 0.1 && (length_of(&clips.join("red-1.mp4")) - 3.0).abs() < 0.1);
    let left = fs::read_dir(&clips).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains(".part."));
    assert_eq!(left.count(), 0, "nothing half stays on the disk");
}

#[tokio::test]
async fn a_file_that_was_not_saved_where_it_should_be_is_told() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    let there = studio.path("Films");
    fs::create_dir(&there).unwrap();
    fs::write(there.join(".ice.0123abcd.part"), "half").unwrap();
    fs::write(there.join(".ice.of mine.part"), "the user's").unwrap();
    // exported, and killed while the copy was made
    let target = there.join("ice.mp4").to_string_lossy().into_owned();
    maker.production.change(|video| video.save_to = Some(target.clone()));
    let video = started_again(&studio, &maker).video();
    assert!(video.error.unwrap().contains("before the video was saved") && video.save_to.is_none());
    assert!(!video.steps.is_done(StepName::Export));
    assert!(!there.join(".ice.0123abcd.part").exists() && there.join(".ice.of mine.part").exists());
    assert!(started_again(&studio, &maker).video().error.is_some(), "until something is done about it");
}

#[tokio::test]
async fn a_saved_file_is_forgotten_only_when_it_is_there() {
    let studio = Studio::open();
    let maker = studio.new_video(|new| new.is_automatic = false).await;
    studio.finish(&maker).await;
    let target = studio.path("ice.mp4").to_string_lossy().into_owned();
    send(&maker, "export", json!({"save_to": target})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.saved, video.save_to), (Some(target.clone()), None));
    assert!(started_again(&studio, &maker).video().error.is_none());
    // stopped by hand: that is no accident
    send(&maker, "export", json!({"save_to": target})).await;
    send(&maker, "stop", json!({})).await;
    studio.finish(&maker).await;
    assert!(started_again(&studio, &maker).video().error.is_none());
}

#[tokio::test]
async fn half_a_form_video_is_not_finished() {
    let studio = Studio::open();
    copy_memory_wall_skill(studio.home.path());
    let ids = add_six_dated_photos(&studio);
    let values =
        |title: &str| json!({"tiles": ids, "title": title, "frame": "9x16", "length": 10}).as_object().unwrap().clone();
    let new = FillIn { skill: "memory-wall".into(), values: values("First"), project: None, title: None };
    let maker = studio.desk.create_fill_in(new).await.unwrap();
    studio.finish(&maker).await;
    send(&maker, "fill_in", json!({"values": values("Second")})).await;
    // its pictures are being replaced now, under the names the old page uses
    until(|| {
        maker
            .production
            .read(|v| v.editing.as_ref().is_some_and(|w| w.jobs.iter().any(|(l, _)| l.starts_with("Mixing"))))
    })
    .await;
    send(&maker, "stop", json!({})).await;
    studio.finish(&maker).await;
    let again = started_again(&studio, &maker);
    assert!(again.command("export", &json!({})).await.is_err(), "the old page with new pictures is no video");
    send(&again, "next", json!({})).await;
    until(|| !again.production.is_running()).await;
    assert!(fs::read_to_string(again.production.web().join("index.html")).unwrap().contains("\"Second\""));
    send(&again, "export", json!({})).await;
    until(|| !again.production.is_running()).await;
    assert!(again.video().steps.is_done(StepName::Export));
}
