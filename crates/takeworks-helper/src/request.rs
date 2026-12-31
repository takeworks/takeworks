//! What an agent asks for.

use serde_json::{Value, json};

use crate::Error;

#[derive(Debug, PartialEq)]
pub(crate) enum Request {
    /// Moments, as they were typed. The app checks them.
    Photo(String),
    /// A tool of the app and its input.
    Run(String, Value),
    /// The answer to the last [`Request::Run`].
    Wait,
    /// A tool from outside: its server, its name and its input.
    Call(String, String, Value),
}

impl Request {
    /// `read` gives the text of a file.
    pub fn parse(arguments: &[String], read: impl Fn(&str) -> std::io::Result<String>) -> Result<Self, Error> {
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        // a shell may have cut the JSON into several arguments
        let input = |parts: &[&str]| {
            let text = parts.join(" ");
            let text = match text.trim() {
                "" => "{}".to_owned(),
                file if file.ends_with(".json") => read(file).map_err(|e| Error::Json(format!("{file}: {e}")))?,
                text => text.to_owned(),
            };
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| Error::Json(e.to_string()))
        };
        match words[..] {
            ["photo", _, ..] => Ok(Self::Photo(words[1..].join(","))),
            ["wait"] => Ok(Self::Wait),
            ["run", tool, ref rest @ ..] => Ok(Self::Run(tool.to_owned(), input(rest)?)),
            ["call", server, tool, ref rest @ ..] => Ok(Self::Call(server.to_owned(), tool.to_owned(), input(rest)?)),
            _ => Err(Error::Usage),
        }
    }

    /// What is written for the app. Nothing when there is only something to wait for.
    pub fn text(&self) -> Option<String> {
        match self {
            Self::Photo(moments) => Some(moments.clone()),
            Self::Run(tool, input) => Some(json!([tool, input]).to_string()),
            Self::Call(server, tool, input) => Some(json!([server, tool, input]).to_string()),
            Self::Wait => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(words: &[&str]) -> Result<Request, Error> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        Request::parse(&words, |file| match file {
            "args.json" => Ok("\u{feff}{\"text\": \"It's \\\"here\\\"\"}".into()),
            _ => Err(std::io::ErrorKind::NotFound.into()),
        })
    }

    #[test]
    fn requests_are_understood() {
        assert_eq!(parse(&["photo", "1,2.5", "3"]).unwrap(), Request::Photo("1,2.5,3".into()));
        assert_eq!(parse(&["wait"]).unwrap(), Request::Wait);
        assert_eq!(parse(&["run", "status"]).unwrap(), Request::Run("status".into(), json!({})));
        let split = ["run", "ask", "{\"question\":", "\"Why?\"}"];
        assert_eq!(parse(&split).unwrap(), Request::Run("ask".into(), json!({"question": "Why?"})));
        let from_file = parse(&["call", "maps", "find", "args.json"]).unwrap();
        assert_eq!(from_file, Request::Call("maps".into(), "find".into(), json!({"text": "It's \"here\""})));
        assert_eq!(from_file.text().unwrap(), r#"["maps","find",{"text":"It's \"here\""}]"#);
    }

    #[test]
    fn other_words_are_refused() {
        for words in [&[][..], &["photo"], &["run"], &["call", "maps"], &["wait", "x"], &["rm", "-rf"]] {
            assert!(matches!(parse(words), Err(Error::Usage)), "{words:?}");
        }
        for words in [["run", "ask", "{"], ["run", "ask", "other.json"]] {
            assert!(matches!(parse(&words), Err(Error::Json(_))), "{words:?}");
        }
    }
}
