//! Photos whose footage did not come in time say nothing about the page.

use super::*;

const LATE: &str = "the footage did not come in time for the photo at second 2.0: it may be black";

fn seen(studio: &Studio, problems: &[&str]) {
    let scenes = json!([{"name": "Glass", "a": 0, "b": 4}]);
    fs::write(studio.path("seen.json"), json!({"problems": problems, "scenes": scenes}).to_string()).unwrap();
}

#[tokio::test]
async fn the_agent_does_not_mend_a_page_for_a_late_photo() {
    let studio = Studio::open();
    seen(&studio, &[LATE]);
    let asked = studio.rule("The app checked the current version", "Mended.", "");
    let maker = studio.new_video(|_| ()).await;
    let video = studio.finish(&maker).await;
    assert_eq!(video.error, None);
    assert!(!asked.exists(), "the page is fine");
    assert_eq!(video.remaining_issues, [LATE]);
}

#[tokio::test]
async fn the_agent_still_mends_what_is_wrong() {
    let studio = Studio::open();
    seen(&studio, &[LATE, "missing file: kit/a.js"]);
    let asked = studio.rule("The app checked the current version", "Mended.", "");
    let maker = studio.new_video(|_| ()).await;
    studio.finish(&maker).await;
    let asked = fs::read_to_string(asked).unwrap();
    assert!(asked.contains("missing file: kit/a.js") && !asked.contains("did not come in time"));
}
