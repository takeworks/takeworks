//! A conversation: a short answer is understood, nothing ends with an empty "noted", and there is something to click.

use super::*;

fn offers(names: &[&str]) -> String {
    let choices: Vec<Value> = names.iter().map(|name| json!({"name": name, "captions": "why"})).collect();
    json!({ "choices": choices }).to_string()
}

/// Suggestions come after the work, so nobody waits for them.
async fn suggested(maker: &Maker) -> Vec<String> {
    for _ in 0..1500 {
        let last = maker.production.read(|video| video.messages.last().cloned()).unwrap();
        if !last.choices.is_empty() {
            return last.choices.into_iter().map(|choice| choice.name).collect();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("nothing was suggested: {:?}", maker.video().messages);
}

#[tokio::test]
async fn a_yes_is_understood_and_the_worker_is_told_what_it_means() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    studio.rule("The person just wrote", &json!({"answer": "Shall I make the glass blue?"}).to_string(), "");
    send(&maker, "message", json!({"text": "What could be better?"})).await;
    studio.finish(&maker).await;

    let chosen = json!({"answer": "I will turn it blue now.", "edit_visuals": "turn the glass blue"});
    let sorted = studio.rule("The person just wrote", &chosen.to_string(), "");
    let act = "echo '<p>blue page</p>' > \"$web/index.html\"";
    let drawn = studio.rule("The person watched the current version", "It is blue.", act);
    send(&maker, "message", json!({"text": "ok do it"})).await;
    let video = studio.finish(&maker).await;
    let sorted = fs::read_to_string(sorted).unwrap();
    assert!(sorted.contains("Person: What could be better?\nYou: Shall I make the glass blue?"), "{sorted}");
    let drawn = fs::read_to_string(drawn).unwrap();
    assert!(drawn.contains("ok do it") && drawn.contains("turn the glass blue"), "{drawn}");
    let said: Vec<&str> = video.messages.iter().rev().take(3).map(|message| message.text.as_str()).collect();
    assert_eq!(said, ["It is blue.", "I will turn it blue now.", "ok do it"]);
}

#[tokio::test]
async fn every_reply_ends_with_something_to_click() {
    let studio = Studio::open();
    studio.rule("three messages they can click", &offers(&["Make it blue", "Shorter", "Add a fish", "More"]), "");
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    assert_eq!(suggested(&maker).await, ["Make it blue", "Shorter", "Add a fish"]);

    studio.rule("The person just wrote", &json!({"answer": "About eight seconds."}).to_string(), "");
    let asked = studio.rule("three messages they can click", &offers(&["Ten seconds", "Five seconds"]), "");
    send(&maker, "message", json!({"text": "How long is it?"})).await;
    studio.finish(&maker).await;
    assert_eq!(suggested(&maker).await, ["Ten seconds", "Five seconds"]);
    let asked = fs::read_to_string(asked).unwrap();
    assert!(asked.contains("(you offered: Make it blue; Shorter; Add a fish)"), "{asked}");
}

#[tokio::test]
async fn an_answer_to_the_first_question_keeps_the_question() {
    let studio = Studio::open();
    let question = json!({"say": "", "calls": [], "ask": "Is it for children or adults?"}).to_string();
    studio.rule("decide YOURSELF which to use", &question, "");
    studio.rule("three messages they can click", &offers(&["For children", "For adults"]), "");
    let maker = studio.new_video(|new| new.choices = None).await;
    studio.finish(&maker).await;
    assert_eq!(suggested(&maker).await, ["For children", "For adults"]);

    let calls = json!([{"tool": "no_voice", "input": {}}]);
    studio.rule("decide YOURSELF which to use", &json!({"say": "I will draw it.", "calls": calls}).to_string(), "");
    send(&maker, "message", json!({"text": "For children"})).await;
    let video = studio.finish(&maker).await;
    assert!(
        video.idea.contains("You asked: Is it for children or adults?\n\nThey added: For children"),
        "{}",
        video.idea
    );
    assert!(video.steps.is_done(StepName::Export));
}

#[tokio::test]
async fn it_asks_once_at_most() {
    let studio = Studio::open();
    let question = json!({"say": "", "calls": [], "ask": "Is it for children or adults?"}).to_string();
    let plan = studio.rule("decide YOURSELF which to use", &question, "");
    let maker = studio.new_video(|new| new.choices = None).await;
    assert_eq!(studio.finish(&maker).await.waiting, Some(Waiting::Start));
    assert!(fs::read_to_string(&plan).unwrap().contains(r#""ask": """#));

    // the agent would ask again, and the video is made the usual way instead
    send(&maker, "message", json!({"text": "I don't know"})).await;
    let video = studio.finish(&maker).await;
    // it gets as far as the voice, which is not installed here
    assert!(video.waiting.is_none() && video.steps.is_done(StepName::Script), "{:?}", video.messages);
    let plans = fs::read_to_string(plan).unwrap();
    let plan = plans.rsplit("You are an agent that makes videos").next().unwrap();
    assert!(plan.contains("Never ask them anything") && !plan.contains(r#""ask": """#), "{plan}");
}

#[tokio::test]
async fn a_failed_drawing_is_drawn_again_without_a_question() {
    let studio = Studio::open();
    let calls = json!([{"tool": "no_voice", "input": {}}]);
    studio.rule("decide YOURSELF which to use", &json!({"say": "I will draw it.", "calls": calls}).to_string(), "");
    studio.rule("index.html", "I could not draw it.", "");
    let question = json!({"say": "", "calls": [], "ask": "Shall I draw the cat myself?"}).to_string();
    studio.rule("ERROR: draw", &question, "");
    let maker = studio.new_video(|new| new.choices = None).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.waiting, video.failures.len()), (None, 3));
    assert!(video.error.is_some() && video.steps.is_done(StepName::Script));
    assert!(video.messages.iter().all(|message| !message.text.contains("Shall I")), "{:?}", video.messages);

    studio.rule("index.html", "I drew a cat.", &format!("echo '{PAGE}' > \"$web/index.html\""));
    studio.rule("The person just wrote", &json!({"answer": "I will draw the cat."}).to_string(), "");
    send(&maker, "message", json!({"text": "draw it"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.waiting, video.error), (None, None));
    assert!(video.steps.is_done(StepName::Export), "it only promised to draw: {:?}", video.messages);
}

#[tokio::test]
async fn a_video_that_waits_after_a_failed_drawing_goes_on() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    // version 0.1.1 asked here, and kept waiting whatever the answer was
    maker.production.change(|video| {
        super::super::reset(video, &[StepName::Visuals, StepName::Check, StepName::Export]);
        video.waiting = Some(Waiting::Start);
    });
    studio.rule("The person just wrote", &json!({"answer": "I will draw the cat."}).to_string(), "");
    send(&maker, "message", json!({"text": "yes"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!((video.waiting, video.error), (None, None));
    assert!(video.steps.is_done(StepName::Visuals));
}

#[tokio::test]
async fn a_finished_montage_does_not_send_old_source_errors_to_message_routing() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    maker.production.change(|video| {
        video.is_beat = true;
        video.chosen_tools = vec![
            ("download_footage".into(), StepName::Sources),
            ("pick_shots".into(), StepName::Script),
            ("cut_to_beat".into(), StepName::Voice),
        ];
        for step in [StepName::Sources, StepName::Script, StepName::Voice] {
            video.steps.get(step).state = takeworks_video::StepState::Done;
        }
        video.failures.push("find_sources_tool: This YouTube video has almost no speech to work from".into());
    });
    let asked = studio.rule("The person just wrote", r#"{"answer":"Cuts follow the beat."}"#, "");
    let request = "How are the cuts timed?";
    let message = Message { text: request.into(), from_user: Truthy(true), ..Message::default() };
    maker.choose_for_message(Some(&message), request).await.unwrap().unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(prompt.contains("cut_to_beat: done"));
    assert!(!prompt.contains("almost no speech"));
    assert_eq!(maker.video().failures.len(), 1);
}

async fn cached_montage(studio: &Studio, count: usize) -> Maker {
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    maker.production.change(|video| {
        video.is_beat = true;
        video.chosen_tools = vec![("pick_shots".into(), StepName::Script)];
    });
    let build = maker.production.folder().join("build");
    fs::create_dir_all(build.join("sheets")).unwrap();
    let duration = (count * 5).max(32);
    let sources = json!([{"index":0,"title":"Play","channel":"Team","duration":duration,"url":"","is_free":true,
        "parts":[{"index":0,"folder":"part","start":0,"end":duration,"offset":0}]}]);
    fs::write(build.join("beat-sources.json"), sources.to_string()).unwrap();
    let shots: Vec<_> = (0..count)
        .map(|i| {
            json!({
                "id":i+1, "source":0,"part":0,"start":i*5,"end":i*5+5,"thumb_at":i*5+2,
                "active_box":{"x0":0,"x1":1,"y0":0,"y1":1},
                "is_black":false,"is_interview":false,"is_title_card":false
            })
        })
        .collect();
    let catalog = json!({"shots":shots,"voices":[],"sheets":[]});
    fs::write(build.join("beat-catalog.json"), catalog.to_string()).unwrap();
    maker
}

#[tokio::test]
async fn an_empty_selection_uses_one_picker_turn_and_no_replan() {
    let studio = Studio::open();
    let maker = cached_montage(&studio, 6).await;
    let build = maker.production.folder().join("build");
    let marker = "You are editing a beat-synced video montage";
    let asked = studio.rule(marker, r#"{"chapters":[{"shots":[]}]}"#, "");
    let error = maker.choose_beat_shots("").await.unwrap_err();
    assert!(error.to_string().contains("selected no shots"), "{error}");
    assert!(!maker.may_plan_again(StepName::Script, &error));
    let prompt = fs::read_to_string(asked).unwrap();
    assert_eq!(prompt.matches(marker).count(), 1);
    assert!(!prompt.contains("half the beat count"));
    assert!(prompt.contains("Limited footage"));
    assert!(!build.join("beat-plan.json").exists());
}

#[tokio::test]
async fn a_corrected_pick_reports_the_timed_result_and_discards_agent_excuses() {
    let studio = Studio::open();
    let maker = cached_montage(&studio, 1).await;
    studio.rule("You are editing a beat-synced video montage", r#"{"chapters":[{"shots":[42]}]}"#, "");
    let fixed = r#"{"chapters":[{"shots":[1]}],"answer":"I cannot make a montage. Pick at least 17 shots."}"#;
    let asked = studio.rule("Your last answer had these mistakes", fixed, "");
    let summary = maker.choose_beat_shots("").await.unwrap();
    assert!(fs::read_to_string(asked).unwrap().contains("Shot #42"));
    assert!(summary.contains("1 shot."), "{summary}");
    assert!(!summary.contains("cannot") && !summary.contains("17 shots"));
    let saved = fs::read_to_string(maker.production.folder().join("build/beat-plan.json")).unwrap();
    let timed: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(timed["shots"].as_array().unwrap().len(), 1);
    assert!(!saved.contains("cannot"));
}

fn saved_montage(maker: &Maker) -> Value {
    serde_json::from_slice(&fs::read(maker.production.folder().join("build/beat-plan.json")).unwrap()).unwrap()
}

#[tokio::test]
async fn ample_footage_keeps_the_edit_after_three_overlapping_voice_replies() {
    let studio = Studio::open();
    let maker = cached_montage(&studio, 96).await;
    maker.production.change(|video| video.idea = "Make a 20 second video".into());
    let voice = |start| json!({"source":0, "part":0, "start":start, "end":start+8, "text":"Team ready"});
    let reply = json!({"chapters":[
        {"name":"Start","shots":(1..=6).collect::<Vec<_>>(),"voices":[voice(0),voice(8)]},
        {"name":"Finish","shots":(7..=20).collect::<Vec<_>>(),"voices":[voice(16)]}
    ]});
    let marker = "You are editing a beat-synced video montage";
    let asked = studio.rule(marker, &reply.to_string(), "");
    let result = maker.choose_beat_shots("").await;
    let prompt = fs::read_to_string(asked).unwrap();
    assert_eq!(prompt.matches(marker).count(), 3);
    assert_eq!(prompt.matches("fit without overlapping").count(), 2);
    result.unwrap();
    let timed = saved_montage(&maker);
    assert_eq!(timed["voices"].as_array().unwrap().len(), 2);
    assert_eq!(timed["shots"].as_array().unwrap().len(), 20);
}

#[tokio::test]
async fn six_shots_use_the_fitted_sequence_after_two_invalid_selections() {
    let studio = Studio::open();
    let maker = cached_montage(&studio, 6).await;
    let marker = "You are editing a beat-synced video montage";
    let asked = studio.rule(marker, r#"{"chapters":[{"name":"Kickoff","shots":[99]}]}"#, "");
    maker.choose_beat_shots("").await.unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert_eq!(prompt.matches(marker).count(), 2);
    let timed = saved_montage(&maker);
    assert_eq!(timed["chapters"][0]["name"], "Kickoff");
    let ids: Vec<_> = timed["shots"].as_array().unwrap().iter().map(|s| s["shot_id"].as_u64().unwrap()).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
}

#[tokio::test]
async fn interview_only_footage_is_offered_and_accepted() {
    let studio = Studio::open();
    let maker = cached_montage(&studio, 1).await;
    let file = maker.production.folder().join("build/beat-catalog.json");
    let mut catalog: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    catalog["shots"][0]["is_interview"] = json!(true);
    fs::write(file, catalog.to_string()).unwrap();
    let marker = "You are editing a beat-synced video montage";
    let asked = studio.rule(marker, r#"{"chapters":[{"shots":[1]}]}"#, "");
    maker.choose_beat_shots("").await.unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert_eq!(prompt.matches(marker).count(), 1);
    assert!(prompt.contains("#1: S1"));
    assert_eq!(saved_montage(&maker)["shots"][0]["shot_id"], 1);
}

#[tokio::test]
async fn vietnamese_narration_without_an_account() {
    let mut studio = Studio::open();
    Arc::get_mut(&mut studio.desk).unwrap().host =
        Arc::new(crate::testing::TestHost { no_account: true, ..Default::default() });
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    maker.production.change(|v| {
        v.language = Some("vi".into());
        v.silent = true;
    });
    let asked = studio.rule("The person just wrote", r#"{"answer":"test","change_voice":"free"}"#, "");
    let message =
        Message {
            text: "Bật chế độ có giọng đọc cho video".into(), from_user: Truthy(true), ..Message::default()
        };
    maker.answer_message(message).await.unwrap();
    assert!(fs::read_to_string(asked).unwrap().contains("- change_voice:"));
    let video = maker.video();
    assert!(!video.silent && video.eleven_voice.is_none());
    assert!(!video.steps.is_done(StepName::Voice));
    assert!(maker.command("narration", &json!({"id":"unknown"})).await.is_err());
    maker.set_local_narration(None);
    assert!(maker.video().silent);
}

#[tokio::test]
async fn studio_voice_requires_consent_and_respects_language() {
    let studio = Studio::open();
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    maker.production.change(|v| {
        v.language = Some("en".into());
        v.silent = true;
    });
    assert!(maker.command("narration", &json!({"id":"free"})).await.is_err());
    send(&maker, "narration", json!({"id":"paid"})).await;
    let video = maker.video();
    assert!(video.silent);
    let request = video.request.unwrap();
    assert_eq!(request.kind, "voice");
    assert!(maker.command("narration", &json!({"id":"off"})).await.is_err());
    send(&maker, "request", json!({"code":request.code,"approved":false})).await;
    assert!(maker.video().silent);
    maker.change_narrator("kokoro:af_heart").await.unwrap();
    let video = maker.video();
    assert!(!video.silent && video.request.is_none());
    assert_eq!(video.english_voice.as_deref(), Some("kokoro:af_heart"));
}
