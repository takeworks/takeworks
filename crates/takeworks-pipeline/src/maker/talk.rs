//! The conversation as an agent needs it: what was said before a message, and what could come next.

use serde_json::{Map, Value};
use takeworks_prompts::TemplatePart;
use takeworks_video::{Message, Video, Waiting, replies};

use super::{Maker, Question, flow::can_read, timeline::is_arranged};
use crate::{Result, text::cut};

/// So many messages before a new one are told again.
const REMEMBERED: usize = 12;
/// How much of each is told, and how much of the last one, which is what people usually answer.
const SHORT: usize = 400;
const LONG: usize = 1500;

/// What was said before the message sent at `at`, oldest first. Empty at the start of a conversation.
pub(super) fn said_before(video: &Video, at: f64) -> String {
    let before = video.messages.iter().filter(|message| message.at < at && !message.text.trim().is_empty());
    let mut before: Vec<&Message> = before.collect();
    let known = before.split_off(before.len().saturating_sub(REMEMBERED));
    let count = known.len();
    let lines = known.into_iter().enumerate().map(|(i, message)| {
        let who = if message.from_user.0 { "Person" } else { "You" };
        let text = message.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let mut line = format!("{who}: {}", cut(&text, if i + 1 == count { LONG } else { SHORT }));
        if !message.choices.is_empty() {
            let names: Vec<&str> = message.choices.iter().map(|choice| choice.name.as_str()).collect();
            line += &format!(" (you offered: {})", names.join("; "));
        }
        line + "\n"
    });
    let lines: String = lines.collect();
    if lines.is_empty() {
        return lines;
    }
    format!(
        "The conversation so far, oldest first. Use it to understand the new message, such as \"yes\", \"the second one\" or an answer to your question. Do not do old requests again.\n<conversation>\n{lines}</conversation>\n\n"
    )
}

/// What the agent understood, for the one who does the work and may not know the conversation.
pub(super) fn meaning(chosen: Option<&Map<String, Value>>, tool: &str) -> String {
    let wish = chosen.and_then(|chosen| chosen.get(tool)).and_then(Value::as_str).unwrap_or_default().trim();
    if wish.is_empty() { String::new() } else { format!("\nWhat they mean, read with the conversation: {wish}") }
}

/// The last words of the agent, when suggestions can go below them: it is done, and it is the person's turn.
fn last_words(video: &Video) -> Option<&Message> {
    let is_ready = can_read(video) || video.waiting == Some(Waiting::Start);
    let is_free = matches!(video.waiting, None | Some(Waiting::Start)) && video.error.is_none();
    let last = video.messages.last().filter(|last| last.from_agent.0 && !last.is_question.0)?;
    // nobody clicks in a video another program asked for
    (is_ready && is_free && video.outside.is_none() && last.choices.is_empty() && !last.text.is_empty()).then_some(last)
}

/// When the last message was sent.
pub(super) fn last_time(video: &Video) -> Option<f64> {
    video.messages.last().map(|last| last.at)
}

impl Maker {
    /// A message as an instruction, with what was said before it.
    pub(super) async fn request_in_talk(&self, message: &Message, parts: &[TemplatePart]) -> Result<String> {
        let before = self.production.read(|video| said_before(video, message.at));
        let request = self.request_of(message, parts).await?;
        Ok(if before.is_empty() { request } else { format!("{before}The new message:\n{request}") })
    }

    /// Offers a few things to click below the last words of the agent, instead of typing. Nobody waits for them, and without an answer
    /// there are none.
    pub(super) async fn suggest_next(&self) {
        let video = self.video();
        let Some(at) = last_words(&video).map(|last| last.at) else { return };
        let language = video.talk_language(self.app_language()).name();
        let scenes: Vec<&str> = video.scenes.iter().map(|scene| scene.name.as_str()).collect();
        let kind = if video.is_beat {
            "a montage cut to the beat of a song. Possible: other shots or pace, captions, titles, another song"
        } else if video.is_cut {
            "a cut of an original video, with its own voices. Possible: other sentences, shorter or longer, titles, captions, zooms, quiet music"
        } else if video.recorded {
            "drawn pictures over the person's own recorded voice. Possible: pictures, movement, captions, sound effects, music. The words cannot change"
        } else if is_arranged(&video) {
            "clips on a timeline. Possible: trimming, order, pace, titles, captions, looks, transitions, music"
        } else {
            "a drawn video with a narrator. Possible: a stronger first line, wording, length, one scene, colours, movement, captions, sound effects, music, voice"
        };
        let prompt = format!(
            r#"You are an agent that makes a short video with a person. It is their turn to write, and you offer three messages they can click instead of typing.
It was requested as: <request>{}</request>
It is {kind}. State: {}.
Scenes: {}
Narration: {}
Known problems: {}

{}- If your LAST words ask them something, the three are the most likely answers, clearly different from each other.
- Otherwise they follow from your last words and are the changes that would improve THIS video the most. Each is concrete, names the scene, line or thing it is about, can be done right away, and is not what they already asked for or turned down. No general advice, nothing that costs money, no posting or exporting.
- "name": the message as the person would type it, at most 45 characters, in {language}.
- "captions": what it would do for the video, at most 80 characters, in {language}.
JSON: {{"choices": [{{"name": "...", "captions": "..."}}]}}. An empty list if nothing useful is left."#,
            cut(&video.idea, 1500),
            if can_read(&video) { "there is a version to watch or it is being made" } else { "not started yet" },
            scenes.join("; "),
            cut(&video.script.join(" / "), 1500),
            cut(&video.remaining_issues.join("; "), 400),
            said_before(&video, f64::MAX),
        );
        let answer = self.ask_if_possible(Question::short(60), &prompt).await;
        let mut choices = answer.get("choices").map(replies).unwrap_or_default();
        choices.truncate(3);
        if choices.is_empty() || self.production.is_running() {
            return;
        }
        self.production.change(|video| {
            // they may have written something, or gone on, in the meantime
            #[expect(clippy::float_cmp, reason = "it is the same number")]
            let is_same = last_words(video).is_some_and(|last| last.at == at);
            if let Some(last) = video.messages.last_mut().filter(|_| is_same) {
                last.choices = choices;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use takeworks_video::{Reply, Truthy};

    use super::*;

    fn message(at: f64, is_mine: bool, text: &str) -> Message {
        Message {
            at,
            from_user: Truthy(is_mine),
            from_agent: Truthy(!is_mine),
            text: text.into(),
            ..Message::default()
        }
    }

    #[test]
    fn an_answer_comes_with_what_was_asked() {
        let mut asked = message(2.0, false, "Blue or\nred?");
        asked.choices = ["Blue", "Red"].map(|name| Reply { name: name.into(), detail: String::new() }).into();
        let messages = vec![message(1.0, true, "Another colour"), asked, message(3.0, true, "the second one")];
        let video = Video { messages, ..Video::default() };
        let before = said_before(&video, 3.0);
        assert!(before.contains("Person: Another colour\nYou: Blue or red? (you offered: Blue; Red)\n"), "{before}");
        assert!(!before.contains("the second one\n"), "the message itself is told apart");
        assert_eq!(said_before(&video, 1.0), "");
    }

    #[test]
    fn a_long_conversation_is_told_from_its_end() {
        let messages =
            (0..40).map(|i| message(f64::from(i), i % 2 == 0, &format!("message {i} {}", "word ".repeat(900))));
        let video = Video { messages: messages.collect(), ..Video::default() };
        let before = said_before(&video, 40.0);
        assert!(before.contains("message 28 ") && !before.contains("message 27 ") && before.contains("message 39 "));
        assert!(before.len() < REMEMBERED * SHORT + LONG + 600, "{}", before.len());
    }
}
