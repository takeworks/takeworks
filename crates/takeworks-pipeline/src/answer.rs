//! Reads what an agent answered. Agents wrap JSON in words, and leave fields out.

use serde_json::{Map, Value};

/// The object in an answer, from the first brace to the last one.
pub(crate) fn object(answer: &str) -> Option<Map<String, Value>> {
    let object = answer.get(answer.find('{')?..=answer.rfind('}')?)?;
    serde_json::from_str(object).ok()
}

/// The first whole object in an answer. Models sometimes close it early and go on, so an `answer` in what is left
/// counts too.
pub(crate) fn first_object(answer: &str) -> Option<Map<String, Value>> {
    let start = &answer[answer.find('{')?..];
    let mut all = serde_json::Deserializer::from_str(start).into_iter::<Map<String, Value>>();
    let mut object = all.next()?.ok()?;
    let rest = &start[all.byte_offset()..];
    if text(&object, "answer", 1).is_empty()
        && let Some((_, late)) = rest.split_once("\"answer\"")
        && let Some(late) = late.trim_start().strip_prefix(':')
        && let Some(Ok(late)) = serde_json::Deserializer::from_str(late).into_iter::<String>().next()
    {
        object.insert("answer".into(), late.into());
    }
    Some(object)
}

/// A field as text without space around it, of at most `max` characters. Empty when it is missing.
pub(crate) fn text(object: &Map<String, Value>, field: &str, max: usize) -> String {
    let text = match object.get(field) {
        None | Some(Value::Null | Value::Bool(false)) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    text.trim().chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_object_that_was_closed_too_early_is_read() {
        let found = first_object("Here: {\"name\": \"Tea\"}, \"answer\": \"I \\\"cut\\\" it.\"}").unwrap();
        assert_eq!((text(&found, "name", 9), text(&found, "answer", 99)), ("Tea".into(), "I \"cut\" it.".into()));
        assert_eq!(first_object("{\"answer\": \"a\"} \"answer\": \"b\"").unwrap()["answer"], "a");
        assert!(first_object("{\"name\": ").is_none() && first_object("nothing").is_none());
    }

    #[test]
    fn the_object_is_found_among_words() {
        let answer =
            object("Sure!\n```json\n{\"a\": \" é long text \", \"b\": {\"c\": 1}, \"d\": null}\n```\nDone").unwrap();
        assert_eq!(text(&answer, "a", 6), "é long");
        assert_eq!((text(&answer, "b", 99).as_str(), text(&answer, "d", 9).as_str()), ("{\"c\":1}", ""));
        for bad in ["", "}{", "{", "no object", "{a: 1}", "[1]"] {
            assert!(object(bad).is_none(), "{bad}");
        }
    }
}
