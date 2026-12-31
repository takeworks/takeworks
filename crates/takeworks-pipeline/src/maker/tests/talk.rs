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
