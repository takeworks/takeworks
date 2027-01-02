//! Skills picked without `#`: the planner may pick one on its own, and a message may ask for another style.

use super::*;
use takeworks_library::ChosenTemplate;

const CHALKBOARD: &str =
    "---\nname: Chalkboard\ndescription: Chalk on a blackboard\n---\n## Look\nChalk drawing on a dark board.\n";
const EDITORIAL: &str = "---\nname: Editorial\ndescription: Serif titles and calm warm footage\n---\n## Look\nSerif titles over warm footage.\n";
const PROMO: &str = "---\nname: Promo\ndescription: Sell something\n---\n## Story\nStart with the viewer's problem.\n## Look\nBright product shots.\n";
const SAFEZONE: &str = "---\nname: SafeZone\ndescription: Keep words clear of the buttons\n---\n## Rules\nKeep words between y=212 and y=1520.\n";

fn add_skill(studio: &Studio, slug: &str, body: &str) {
    let folder = studio.path("skills").join(slug);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("SKILL.md"), body).unwrap();
}

fn planned(calls: Value, skill: &str) -> String {
    json!({"say": "I will draw it.", "calls": calls, "skill": skill}).to_string()
}

#[tokio::test]
async fn the_planner_picks_a_fitting_skill_and_says_so() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    add_skill(&studio, "safezone", SAFEZONE);
    let asked = studio.rule(
        "decide YOURSELF which to use",
        &planned(json!([{"tool": "no_voice", "input": {}}]), "chalkboard"),
        "",
    );
    let maker = studio.new_video(|new| new.choices = None).await;
    let video = studio.finish(&maker).await;
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(prompt.contains("- chalkboard: Chalkboard. Chalk on a blackboard"), "{prompt}");
    assert!(prompt.contains("Pick at most ONE skill") && prompt.contains(r#""skill": null"#), "{prompt}");
    assert!(!prompt.contains("safezone"), "a rule-only skill is not offered: {prompt}");
    assert_eq!(video.templates.len(), 1);
    assert_eq!(video.templates[0].slug, "chalkboard");
    assert_eq!(video.templates[0].look, "Chalk drawing on a dark board.");
    assert!(video.first_templates.contains(&"Chalkboard".to_owned()));
    assert!(
        video.messages.iter().any(|message| message.from_agent.0 && message.text.contains("Chalkboard")),
        "the person is told which skill was picked: {:?}",
        video.messages
    );
}

#[tokio::test]
async fn a_tagged_skill_is_never_swapped_and_the_catalog_is_not_offered() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    add_skill(&studio, "promo", PROMO);
    let asked = studio.rule(
        "decide YOURSELF which to use",
        &planned(json!([{"tool": "no_voice", "input": {}}]), "chalkboard"),
        "",
    );
    let maker = studio
        .new_video(|new| {
            new.choices = None;
            new.idea = "Make a promo video #Promo for my app".into();
        })
        .await;
    let video = studio.finish(&maker).await;
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(!prompt.contains("Skills you may pick"), "{prompt}");
    assert!(prompt.contains("They chose templates: Promo"), "{prompt}");
    assert_eq!(video.templates.len(), 1);
    assert_eq!(video.templates[0].slug, "promo");
}

#[tokio::test]
async fn an_unknown_skill_is_ignored() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    studio.rule(
        "decide YOURSELF which to use",
        &planned(json!([{"tool": "no_voice", "input": {}}]), "does-not-exist"),
        "",
    );
    let maker = studio.new_video(|new| new.choices = None).await;
    let video = studio.finish(&maker).await;
    assert!(video.templates.is_empty());
    assert!(!video.messages.iter().any(|message| message.text.contains("skill")));
}

#[tokio::test]
async fn a_later_plan_does_not_swap_the_picked_skill() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    add_skill(&studio, "editorial", EDITORIAL);
    studio.rule("decide YOURSELF which to use", &planned(json!([{"tool": "no_voice", "input": {}}]), "chalkboard"), "");
    let maker = studio.new_video(|new| new.choices = None).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.templates[0].slug, "chalkboard");

    let asked = studio.rule(
        "decide YOURSELF which to use",
        &planned(json!([{"tool": "no_voice", "input": {}}]), "editorial"),
        "",
    );
    maker.plan().await.unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(!prompt.contains("Skills you may pick"), "{prompt}");
    assert_eq!(maker.video().templates.len(), 1);
    assert_eq!(maker.video().templates[0].slug, "chalkboard");
}

#[tokio::test]
async fn a_style_switch_in_chat_offers_the_skill_catalog() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    add_skill(&studio, "safezone", SAFEZONE);
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    for request in
        ["đổi sang kiểu bảng phấn", "switch to editorial style", "try a different style", "dùng skill promo đi"]
    {
        let asked = studio.rule("The person just wrote", r#"{"answer":"Switching now.","use_skill":"chalkboard"}"#, "");
        let message = Message { text: request.into(), from_user: Truthy(true), ..Message::default() };
        let chosen = maker.choose_for_message(Some(&message), request).await.unwrap().unwrap();
        let prompt = fs::read_to_string(asked).unwrap();
        assert!(prompt.contains("- use_skill:") && prompt.contains("- chalkboard: Chalkboard"), "{request}: {prompt}");
        assert!(!prompt.contains("safezone"), "{request}: {prompt}");
        assert_eq!(chosen["use_skill"], "chalkboard", "{request}");
    }
    let asked = studio.rule("The person just wrote", r#"{"answer":"It is eight seconds."}"#, "");
    let request = "How long is it?";
    let message = Message { text: request.into(), from_user: Truthy(true), ..Message::default() };
    let chosen = maker.choose_for_message(Some(&message), request).await.unwrap().unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(!prompt.contains("- use_skill:"), "{prompt}");
    assert!(chosen.get("use_skill").is_none());
}

#[tokio::test]
async fn a_message_that_already_tagged_a_skill_does_not_offer_use_skill() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    let asked = studio.rule("The person just wrote", r#"{"answer":"Got it."}"#, "");
    let request = "đổi sang kiểu này";
    let message = Message {
        text: "#Chalkboard đổi sang kiểu này".into(),
        templates: vec![ChosenTemplate {
            slug: "chalkboard".into(),
            name: "Chalkboard".into(),
            look: "Chalk drawing on a dark board.".into(),
            ..ChosenTemplate::default()
        }],
        from_user: Truthy(true),
        ..Message::default()
    };
    maker.choose_for_message(Some(&message), request).await.unwrap().unwrap();
    let prompt = fs::read_to_string(asked).unwrap();
    assert!(!prompt.contains("- use_skill:"), "{prompt}");
}

#[tokio::test]
async fn an_offered_skill_is_applied_like_a_tag() {
    let studio = Studio::open();
    add_skill(&studio, "chalkboard", CHALKBOARD);
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    studio.rule("The person just wrote", r#"{"answer":"Mình đổi sang bảng phấn.","use_skill":"chalkboard"}"#, "");
    let drawn = studio.rule(
        "The person watched the current version",
        "I redrew it in chalk.",
        "echo '<!doctype html><title>x</title><p>chalk page</p>' > \"$web/index.html\"",
    );
    send(&maker, "message", json!({"text": "đổi sang kiểu bảng phấn"})).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.templates.last().unwrap().slug, "chalkboard");
    let prompt = fs::read_to_string(drawn).unwrap();
    assert!(prompt.contains("Chalk drawing on a dark board."), "{prompt}");
    assert!(
        video.messages.iter().any(|message| message.from_agent.0 && message.text.contains("Chalkboard")),
        "the person is told which skill is used: {:?}",
        video.messages
    );
    assert!(!maker.versions().is_empty(), "the page before the change is kept for undo");
}
