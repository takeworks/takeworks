//! Questions about a finished narration: to a first-time listener, and to a fact checker.

use takeworks_video::Video;

use crate::{Studio, footage::seen_files, narration::NO_SOURCES, templates::Kit, variety};

/// Asks for the answer in the user's language, without touching quoted sentences.
pub fn report_language(studio: &Studio, video: &Video) -> String {
    format!(
        " Write \"reason\", \"ask\" and \"choices\" in {}; copy \"sentence\" word for word.",
        studio.talk_language(video)
    )
}

fn promo_note(studio: &Studio, video: &Video) -> &'static str {
    if variety::is_promo(studio, video) {
        " This is a short promo. The product's own page is good enough evidence for its features, so do not ask for hedging. Short punchy lines are not mistakes, and the pictures will show the rest."
    } else {
        ""
    }
}

/// What to ask someone who hears the narration once.
pub fn listener(studio: &Studio, video: &Video, narration: &str) -> String {
    let who = if video.language().is_english() { "native English speaker" } else { "Vietnamese person" };
    let promo = promo_note(studio, video);
    format!(
        r#"You are an ordinary {who} who knows nothing about the topic and has just HEARD a short video exactly once. What you heard:
"{narration}"
Be honest and strict.{promo} JSON: {{"retell": "retell it in 2 sentences, only what you really understood", "stumbles": [{{"sentence": "the exact sentence", "reason": "not understood, jumps, unclear who or what, sounds translated, or not needed"}}]}}. Leave the list empty if nothing tripped you."#
    )
}

/// What to ask a fact checker. `sources` is the text the narration was written from.
pub fn checker(studio: &Studio, video: &Video, sources: &str, narration: &str) -> String {
    let report = report_language(studio, video);
    if sources == NO_SOURCES {
        let request = studio.full_request(video);
        let seen = seen_files(video);
        return format!(
            r#"You check the narration of a video made without research. The person only gave: "{request}"
{seen}
NARRATION: "{narration}"

Find sentences that add a number, a real person's name, a real event or a research finding the person did not give. Fiction, feelings, advice and comparisons are NOT mistakes. JSON: {{"script": [{{"sentence": "the exact sentence", "reason": "short reason"}}]}}. Empty list if there are none.{report}"#
        );
    }
    let (promo, seen) = (promo_note(studio, video), seen_files(video));
    let calm = if Kit::for_story(studio, video) == Some(Kit::Paintings) {
        " This is encouragement: advice, how the listener feels and comparisons are NOT mistakes. Check only real people, real events, numbers and quotes."
    } else {
        ""
    };
    format!(
        r#"You check facts.{promo}{calm} NARRATION: "{narration}"

SOURCES
{sources}
{seen}
Find places that are wrong, surer than the source, resting only on a weak source, or where sources disagree and the narration hides it. JSON: {{"script": [{{"sentence": "the exact sentence", "reason": "short reason"}}], "ask": "", "choices": []}}. Empty list if there are none. "ask" is almost always empty: only when sources CONTRADICT each other on the very answer of the video and the narration picks a side without grounds, write one short, easy question for the person, and in "choices" give 2 to 4 answers: [{{"name": "under 8 words", "captions": "one short sentence: which source says so, or how the video would change"}}]. If "ask" is empty, so is "choices".{report}"#
    )
}
