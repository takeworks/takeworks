//! Writes the narration, lets others read it, and changes it when the user asks.

use std::time::Duration;

use serde_json::{Map, Value};
use takeworks_agent::turn::{Event, Inbox};
use takeworks_prompts as prompts;
use takeworks_settings::AgentId;
use takeworks_video::{Doubt, Video, cut_title, replies, split_sentences};

use super::{Maker, Question, plan::SHORTEST_SCRIPT};
use crate::{
    Error, Result, answer,
    crew::Turn,
    text::{counted, cut},
};

/// How many sentences are shown as doubtful.
const MOST_DOUBTS: usize = 6;

/// What a writer handed in.
#[derive(Debug, PartialEq)]
struct Draft {
    title: String,
    narration: String,
    pronunciation: Map<String, Value>,
}

impl Draft {
    /// The first line is the title. After a line of `===` comes how to say the names.
    fn read(answer: &str) -> Option<Self> {
        let (title, rest) = answer.trim().split_once('\n')?;
        let (narration, more) = rest.split_once("===").unwrap_or((rest, ""));
        let narration = narration.trim().to_owned();
        let names = answer::object(more).and_then(|more| more.get("reading_style")?.as_object().cloned());
        let is_complete = narration.chars().count() >= SHORTEST_SCRIPT;
        is_complete.then(|| Self {
            title: title.trim_matches([' ', '#', '*', '"']).to_owned(),
            narration,
            pronunciation: names.unwrap_or_default(),
        })
    }

    fn put_into(&self, video: &mut Video) {
        video.script = split_sentences(&self.narration);
        video.name = cut_title(if self.title.is_empty() { &video.idea } else { &self.title }, 60);
        let names = self.pronunciation.iter().filter(|(name, said)| !name.is_empty() && said.is_string());
        video.pronunciation = names.map(|(name, said)| (name.clone(), said.clone())).collect();
    }
}

impl Maker {
    /// Asks for a narration. With Claude the words show up while it writes.
    async fn write(&self, log: &str, prompt: &str, is_quiet: bool) -> Result<Draft> {
        let agent = self.agent()?;
        let is_claude = agent == AgentId::Claude;
        let format = self.production.read(prompts::answer_format);
        let before = if is_claude { "" } else { "Answer in plain text and use no tools.\n\n" };
        let prompt = format!("{before}{prompt}{format}");
        let usual = if is_claude { "" } else { "medium" };
        let turn = Turn {
            effort: self.desk.crew.chosen_effort(agent)?.unwrap_or_else(|| usual.to_owned()),
            is_large: true,
            patience: Duration::from_secs(300),
            ..Turn::new(agent)
        };
        if !is_quiet {
            self.production.start_text("script");
        }
        let mut said = String::new();
        let mut show = |event: Event| {
            if let (Event::Words(words), true, false) = (event, is_claude, is_quiet) {
                said += &words;
                self.production.write(|text| *text = narration_so_far(&said).to_owned());
            }
        };
        let answer = self.turn(turn, &prompt, None, &Inbox::default(), &mut show).await;
        if !is_quiet {
            if let Ok(answer) = &answer {
                self.production.write(|text| *text = narration_so_far(&answer.text).trim().to_owned());
            }
            self.production.end_text();
        }
        let answer = answer?.text;
        self.log(log, &answer);
        Draft::read(&answer).ok_or(Error::ShortNarration)
    }

    async fn instructions(&self) -> Result<prompts::Narration> {
        self.with_studio(|studio, video| Ok(prompts::script(studio, video)?)).await
    }

    /// A fact checker reads the narration.
    async fn check_facts(&self, log: &str, sources: &str, narration: &str) -> Result<Map<String, Value>> {
        let (sources, narration) = (sources.to_owned(), narration.to_owned());
        let prompt = self.with_studio(move |studio, video| Ok(prompts::checker(studio, video, &sources, &narration)));
        self.review(log, &prompt.await?).await
    }

    /// Writes the narration.
    pub(super) async fn write_script(&self) -> Result<()> {
        if let Some(given) = self.production.read(|video| video.given_script.clone()).filter(|text| !text.is_empty()) {
            return self.use_given_script(&given).await;
        }
        self.look_at_folders().await?;
        let prompts::Narration { instructions, sources } = self.instructions().await?;
        self.production.step("Writing the first draft");
        let mut draft = self.write("2-write", &instructions, false).await?;
        self.production.change(|video| draft.put_into(video));

        // somebody who knows nothing about it, and somebody who knows the sources
        self.production.step("Testing it on a fresh listener and checking sources");
        let narration = draft.narration.clone();
        let hears = self.with_studio(move |studio, video| Ok(prompts::listener(studio, video, &narration))).await?;
        let (heard, checked) =
            tokio::try_join!(self.review("2-hear", &hears), self.check_facts("2-check", &sources, &draft.narration))?;
        let mut checked = checked;
        if has_items(&heard, "stumbles") || has_items(&checked, "script") {
            self.production.step("Rewriting the confusing parts");
            let prompt =
                prompts::rewrite(&instructions, &draft.narration, &Value::Object(heard), &Value::Object(checked));
            draft = self.write("2-write-again", &prompt, false).await?;
            self.production.change(|video| draft.put_into(video));
            self.production.step("Checking against sources again");
            checked = self.check_facts("2-check-again", &sources, &draft.narration).await?;
        }
        // a sentence that is still wrong is fixed before it is recorded
        for round in 1..=2 {
            let wrong = checked.get("script").cloned().unwrap_or_default();
            let count = wrong.as_array().map_or(0, Vec::len);
            if count == 0 || !answer::text(&checked, "ask", 1).is_empty() {
                break;
            }
            self.production.step(&format!("Fixing {} that don't match the sources", counted(count, "line")));
            let prompt = prompts::fix_facts(&instructions, &draft.narration, &wrong);
            draft = self.write(&format!("2-fix-sources-{round}"), &prompt, false).await?;
            self.production.change(|video| draft.put_into(video));
            self.production.step("Checking the fixed lines");
            checked = self.check_facts(&format!("2-check-{}", round + 2), &sources, &draft.narration).await?;
        }
        self.production.change(|video| {
            video.doubts = doubts(&checked);
            video.ask = Some(answer::text(&checked, "ask", 300)).filter(|ask| !ask.is_empty());
            video.choices = checked.get("choices").map(replies).unwrap_or_default();
        });
        Ok(())
    }

    /// The user's own words stay as they are. The sources only show what may be wrong.
    async fn use_given_script(&self, given: &str) -> Result<()> {
        self.production.step("Using your script as written");
        let script = split_sentences(given);
        let title = cut_title(script.first().map_or("", String::as_str), 60);
        self.production.change(|video| {
            (video.script, video.name) = (script, title);
            video.pronunciation.clear();
            video.doubts.clear();
        });
        if self.has_sources_file() {
            self.production.step("Checking against sources");
            let doubts = self.doubts_about_spoken_words().await?;
            self.production.change(|video| video.doubts = doubts);
        }
        Ok(())
    }

    /// For words that are not going to change: only says where the sources disagree.
    pub(super) async fn doubts_about_spoken_words(&self) -> Result<Vec<Doubt>> {
        let sources = self.read_sources()?.into_iter().enumerate();
        let sources = sources.map(|(i, page)| format!("[{}] {} ({})\n{}", i + 1, page.title, page.url, page.text));
        let sources = sources.collect::<Vec<_>>().join("\n\n");
        let words = self.production.read(|video| video.script.join(" "));
        let language = self.with_studio(|studio, video| Ok(prompts::report_language(studio, video))).await?;
        let prompt = format!(
            r#"You check the facts in the narration a person wrote or recorded. NARRATION: "{words}"

SOURCES
{sources}

Only report where the SOURCES show that something is wrong, or where it is said with far more certainty than the sources have. Leave everyday talk and comparisons alone. When the sources do not mention something, write that the sources found do not mention it. JSON: {{"script": [{{"sentence": "the sentence, copied exactly", "reason": "short"}}]}}. An empty list when there is nothing.{language}"#
        );
        Ok(doubts(&self.review("2-check", &prompt).await?))
    }

    /// Changes the narration the way the user asks. What changed has to be recorded again.
    pub(super) async fn change_script(&self, wish: &str, is_quiet: bool) -> Result<()> {
        self.production.step("Editing the script");
        let old = self.production.read(|video| video.script.clone());
        let is_recorded = self.production.read(|video| video.recorded);
        let answer = if is_recorded {
            Some(self.change_recorded_words(wish).await?)
        } else {
            let prompts::Narration { instructions, .. } = self.instructions().await?;
            let prompt = prompts::edit_script(&instructions, &old.join(" "), wish);
            let draft = self.write("2-fix", &prompt, is_quiet).await?;
            self.production.change(|video| {
                draft.put_into(video);
                video.doubts.clear();
            });
            None
        };
        let (new, count) = self.production.change(|video| {
            video.changed = changed_sentences(&old, &video.script);
            video.must_record_again |= video.script != old;
            (video.script.clone(), video.changed.len())
        });
        let numbers = || {
            let changed = self.production.read(|video| video.changed.clone());
            changed.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(", ")
        };
        self.say(match answer {
            Some(answer) => answer,
            None if new == old => "I read it again and no line needs to change.".into(),
            None if count == 0 => "I removed some lines. The rest are unchanged.".into(),
            None if count > 4 => format!("I rewrote {count} of {} lines. The new ones are marked.", new.len()),
            None => format!("I changed line {}. The others are unchanged.", numbers()),
        });
        Ok(())
    }

    /// For a recording only the letters of a caption can change, or a whole sentence goes.
    async fn change_recorded_words(&self, wish: &str) -> Result<String> {
        let script = self.production.read(|video| video.script.clone());
        let language = self.production.read(|video| video.talk_language(self.app_language()).name());
        let prompt = format!(
            r#"A person recorded the voice of their video. The sentences now, in order:
{}
They wrote: {wish}
You can only correct the WORDS of the captions, or drop a whole sentence (an empty string ""). Do not add sentences, because there is no voice for them. Return exactly {} items. JSON: {{"sentence": ["..."], "answer": "one sentence in {language} that tells them what you changed, or why you could not"}}"#,
            serde_json::to_string(&script).unwrap_or_default(),
            script.len()
        );
        let answer = self.review("2-fix", &prompt).await?;
        let sentences = answer.get("sentence").and_then(Value::as_array).cloned().unwrap_or_default();
        let sentences = sentences.iter().map(|text| text.as_str().unwrap_or_default().trim().to_owned()).collect();
        self.production.change(|video| set_recorded_words(video, sentences))?;
        Ok(Some(answer::text(&answer, "answer", 600)).filter(|text| !text.is_empty()).unwrap_or("Done.".into()))
    }

    /// Whether a message wants to change the narration, and whether the pictures. When it is not clear it goes to
    /// the pictures: that agent can answer by itself.
    pub(super) async fn sort_message(&self, message: &str) -> (bool, bool) {
        let prompt = format!(
            "A short video has a NARRATION (the words that are spoken) and PICTURES (drawn scenes, colours, movement, captions, type size). The person making it wrote:\n<message>{message}</message>\nWhat has to change to do exactly what it says? Answer with exactly one of these three: NARRATION (rewrite, add, remove or change words that are spoken), PICTURES (pictures, captions, music, or only a question), BOTH. A sentence that is only mentioned to point at a picture means PICTURES."
        );
        let agent = self.agent();
        let answer = match agent {
            // the smallest model is enough for one word
            Ok(AgentId::Claude) => {
                let turn = Turn {
                    model: Some("haiku".into()),
                    patience: Duration::from_secs(40),
                    ..Turn::new(AgentId::Claude)
                };
                self.turn(turn, &prompt, None, &Inbox::default(), &mut |_| ()).await.map(|answer| answer.text)
            }
            _ => self.ask(Question::short(60), &prompt).await,
        };
        let answer = answer.unwrap_or_default().to_uppercase();
        let is_both = answer.contains("BOTH");
        let changes_words = is_both || answer.contains("NARRATION");
        (changes_words, is_both || !changes_words || answer.contains("PICTURES"))
    }
}

/// The narration in an answer that may still be growing.
fn narration_so_far(answer: &str) -> &str {
    let rest = answer.split_once('\n').map_or("", |(_, rest)| rest);
    let narration = rest.split_once("===").map_or(rest, |(narration, _)| narration);
    narration.trim_end_matches('=').trim_start()
}

fn has_items(answer: &Map<String, Value>, field: &str) -> bool {
    answer.get(field).and_then(Value::as_array).is_some_and(|items| !items.is_empty())
}

fn doubts(answer: &Map<String, Value>) -> Vec<Doubt> {
    let items = answer.get("script").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object);
    let doubts = items.map(|item| Doubt {
        sentence: answer::text(item, "sentence", 1000),
        reason: cut(&answer::text(item, "reason", 260), 260),
        ..Doubt::default()
    });
    doubts.take(MOST_DOUBTS).collect()
}

/// Which sentences are new.
pub(super) fn changed_sentences(old: &[String], new: &[String]) -> Vec<usize> {
    (0..new.len()).filter(|&i| !old.contains(&new[i])).collect()
}

/// Gives the sentences of a recording other words. An empty one takes its sound with it.
pub(super) fn set_recorded_words(video: &mut Video, sentences: Vec<String>) -> Result<()> {
    if sentences.len() != video.script.len() || video.passages.len() != sentences.len() {
        return Err(Error::OtherSentences);
    }
    if sentences.iter().all(String::is_empty) {
        return Err(Error::EmptyScript);
    }
    let kept = sentences.iter().zip(&video.passages).filter(|(text, _)| !text.is_empty());
    video.passages = kept.map(|(_, passage)| *passage).collect();
    video.script = sentences.into_iter().filter(|text| !text.is_empty()).collect();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_has_a_title_a_narration_and_names() {
        let narration = "One sentence that is long enough. ".repeat(4);
        let draft =
            Draft::read(&format!("## \"A title\"\n\n{narration}\n===\n{{\"reading_style\": {{\"NASA\": \"na sa\"}}}}"));
        let draft = draft.unwrap();
        assert_eq!((draft.title.as_str(), draft.narration.as_str()), ("A title", narration.trim()));
        let mut video = Video::default();
        draft.put_into(&mut video);
        assert_eq!((video.script.len(), video.pronunciation["NASA"].as_str()), (4, Some("na sa")));
        for short in ["", "Only a title", "A title\nToo short.", "A title\n===\n{}"] {
            assert!(Draft::read(short).is_none(), "{short}");
        }
    }

    #[test]
    fn only_the_narration_shows_up_while_it_is_written() {
        for (answer, seen) in
            [("Tit", ""), ("T\n\nOne", "One"), ("T\nOne.\n==", "One.\n"), ("T\nOne.\n===\n{", "One.\n")]
        {
            assert_eq!(narration_so_far(answer), seen);
        }
    }

    #[test]
    fn a_recorded_sentence_can_change_or_go() {
        let mut video = Video {
            script: vec!["a".into(), "b".into(), "c".into()],
            passages: vec![(0, 1), (2, 3), (4, 5)],
            ..Video::default()
        };
        assert!(set_recorded_words(&mut video, vec!["a".into()]).is_err());
        assert!(set_recorded_words(&mut video, vec![String::new(); 3]).is_err());
        set_recorded_words(&mut video, vec!["A".into(), String::new(), "c".into()]).unwrap();
        assert_eq!((video.script, video.passages), (vec!["A".to_owned(), "c".into()], vec![(0, 1), (4, 5)]));
    }
}
