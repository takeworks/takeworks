//! ElevenLabs: reads for credits of the user's account.

use std::{io, time::Duration};

use base64::Engine as _;
use reqwest::{Client, Response, redirect::Policy};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Error, Result, Voice};

/// The model that reads.
pub(crate) const MODEL: &str = "eleven_v4";
/// How steady the voice is. It is a part of the name of every recording.
pub(crate) const STABILITY: &str = "0.5";
const ADDRESS: &str = "https://api.elevenlabs.io";
const READING: Duration = Duration::from_secs(90);
const ASKING: Duration = Duration::from_secs(20);

/// Talks to ElevenLabs. The key comes with every call and is never kept or logged.
#[derive(Debug, Clone)]
pub struct ElevenLabs {
    web: Client,
    address: String,
}

/// A sentence that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct Spoken {
    /// The sound, as MP3.
    pub sound: Vec<u8>,
    /// Every word with the seconds it starts and ends.
    pub words: Vec<(String, f64, f64)>,
    /// What it cost.
    pub credits: u64,
}

#[derive(Deserialize)]
struct Answer {
    audio_base64: String,
    #[serde(default)]
    alignment: Option<Alignment>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Alignment {
    characters: Vec<String>,
    character_start_times_seconds: Vec<f64>,
    character_end_times_seconds: Vec<f64>,
}

impl Alignment {
    fn words(self) -> Vec<(String, f64, f64)> {
        let mut words: Vec<(String, f64, f64)> = Vec::new();
        let mut in_word = false;
        let times = self.character_start_times_seconds.into_iter().zip(self.character_end_times_seconds);
        for (character, (start, end)) in self.characters.into_iter().zip(times) {
            let is_space = !character.is_empty() && character.chars().all(char::is_whitespace);
            match words.last_mut().filter(|_| in_word) {
                _ if is_space => {}
                Some(word) => {
                    word.0.push_str(&character);
                    word.2 = end;
                }
                None => words.push((character, start, end)),
            }
            in_word = !is_space;
        }
        words
    }
}

impl ElevenLabs {
    /// `address` replaces the usual one with a server of this computer, for tests.
    pub fn new(address: Option<String>) -> Result<Self> {
        let client = Client::builder().redirect(Policy::none()).https_only(address.is_none());
        let web = client.connect_timeout(ASKING).build().map_err(|e| Error::Io(io::Error::other(e)))?;
        Ok(Self { web, address: address.unwrap_or_else(|| ADDRESS.to_owned()) })
    }

    async fn get(&self, key: &str, path: &str) -> Result<Response> {
        let question = self.web.get(format!("{}{path}", self.address)).header("xi-api-key", key).timeout(ASKING);
        question.send().await.map_err(|_| Error::ElevenLabsAway)
    }

    /// Asks whether a key works. Nothing is read, so it costs nothing.
    pub async fn check(&self, key: &str) -> Result<()> {
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if !(20..=200).contains(&key.len()) || !key.chars().all(fits) {
            return Err(Error::BadKey);
        }
        let answer = self.get(key, "/v1/user").await?;
        let status = answer.status();
        if status.is_success() {
            return Ok(());
        }
        // a key that may only read aloud is a good key
        if answer.text().await.unwrap_or_default().contains("missing_permissions") {
            return Ok(());
        }
        Err(match status.as_u16() {
            400 | 401 | 403 => Error::KeyRejected,
            status => Error::ElevenLabsBroken(status),
        })
    }

    /// The voices of the account. Costs nothing.
    pub async fn voices(&self, key: &str) -> Result<Vec<Voice>> {
        let answer = self.get(key, "/v1/voices").await?;
        match answer.status().as_u16() {
            200 => {}
            401 | 403 => return Err(Error::KeyWithoutVoices),
            status => return Err(Error::ElevenLabsBroken(status)),
        }
        let answer: Value = answer.json().await.map_err(|_| Error::ElevenLabsAway)?;
        let voices = answer["voices"].as_array().ok_or(Error::ElevenLabsAway)?;
        Ok(voices.iter().filter_map(voice).collect())
    }

    /// Reads one sentence. It asks again only when it was told to wait, which costs nothing.
    pub async fn speak(&self, key: &str, voice: &str, text: &str, language: &str) -> Result<Spoken> {
        if voice.is_empty() || !voice.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err(Error::BadVoice(voice.to_owned()));
        }
        let address = format!("{}/v1/text-to-speech/{voice}/with-timestamps?output_format=mp3_44100_128", self.address);
        let question = json!({"text": text, "model_id": MODEL, "language_code": language,
            "voice_settings": {"stability": 0.5, "similarity_boost": 0.75}});
        let mut tries = 0;
        let answer = loop {
            let sent = self.web.post(&address).header("xi-api-key", key).json(&question).timeout(READING).send().await;
            let answer = sent.map_err(|_| Error::ElevenLabsAway)?;
            let status = answer.status().as_u16();
            if answer.status().is_success() {
                break answer;
            }
            if !matches!(status, 409 | 429) || tries == 3 {
                let why = answer.text().await.unwrap_or_default().chars().take(400).collect();
                return Err(Error::ElevenLabsRefused(status, why));
            }
            tokio::time::sleep(Duration::from_secs(2 + 2 * tries)).await;
            tries += 1;
        };
        let count = |name: &str| answer.headers().get(name)?.to_str().ok()?.parse().ok().filter(|count| *count > 0);
        let credits = count("character-cost").or_else(|| count("x-character-count"));
        let credits = credits.unwrap_or(text.chars().count() as u64);
        let answer: Answer = answer.json().await.map_err(|_| Error::ElevenLabsAway)?;
        let sound = base64::engine::general_purpose::STANDARD.decode(answer.audio_base64);
        let sound = sound.map_err(|_| Error::VoiceFailed("ElevenLabs sent no sound".into()))?;
        Ok(Spoken { sound, words: answer.alignment.unwrap_or_default().words(), credits })
    }
}

/// A voice of the account, described in Vietnamese like the ones of this computer.
fn voice(voice: &Value) -> Option<Voice> {
    let id = voice["voice_id"].as_str()?;
    let label = |name: &str| voice["labels"][name].as_str().unwrap_or_default();
    let (name, more) = match voice["name"].as_str().unwrap_or_default().split_once(" - ") {
        Some((name, more)) => (name, more),
        None => (voice["name"].as_str().unwrap_or_default(), ""),
    };
    let short = |text: &str| text.trim().chars().take(60).collect::<String>();
    let gender = match label("gender") {
        "male" => "nam",
        "female" => "nữ",
        "neutral" => "trung tính",
        _ => "",
    };
    let age = match label("age") {
        "young" => "trẻ",
        "middle_aged" | "middle-aged" => "trung niên",
        "old" => "lớn tuổi",
        _ => "",
    };
    let accent = label("accent").to_lowercase();
    let accent = match accent.as_str() {
        "" => String::new(),
        "american" => "giọng Mỹ".into(),
        "british" => "giọng Anh".into(),
        "australian" => "giọng Úc".into(),
        "irish" => "giọng Ireland".into(),
        "northern" => "giọng miền Bắc".into(),
        "southern" => "giọng miền Nam".into(),
        "central" => "giọng miền Trung".into(),
        other => {
            let mut letters = other.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
            format!("giọng {first}{}", letters.as_str())
        }
    };
    let about = [gender.to_owned(), age.to_owned(), accent, short(more)];
    let about: Vec<String> = about.into_iter().filter(|part| !part.is_empty()).collect();
    let preview = voice["preview_url"].as_str().filter(|url| url.starts_with("https://")).unwrap_or_default();
    let name = Some(short(name)).filter(|name| !name.is_empty()).unwrap_or_else(|| id.to_owned());
    let language = voice["labels"]["language"].as_str().unwrap_or("en");
    Some(Voice {
        id: id.to_owned(),
        name,
        about: about.join(", "),
        preview: preview.to_owned(),
        other: language != "en",
        machine: false,
    })
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    fn expected() -> Value {
        serde_json::from_str(include_str!("../tests/fixtures/takes.json")).unwrap()
    }

    /// Answers every connection with the next of these.
    async fn server(answers: Vec<String>) -> (ElevenLabs, tokio::task::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut connection, _) = listener.accept().await.unwrap();
                let mut request = vec![0; 8192];
                let length = connection.read(&mut request).await.unwrap();
                asked.push(String::from_utf8_lossy(&request[..length]).into_owned());
                connection.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        (ElevenLabs::new(Some(address)).unwrap(), served)
    }

    fn answer(status: &str, headers: &str, body: &str) -> String {
        format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n{headers}\r\n{body}", body.len())
    }

    #[test]
    fn letters_become_the_words_of_python() {
        for case in expected()["alignments"].as_array().unwrap() {
            let alignment: Alignment = serde_json::from_value(case["alignment"].clone()).unwrap();
            assert_eq!(json!(alignment.words()), case["words"]);
        }
    }

    #[test]
    fn voices_are_described_as_in_python() {
        let expected = expected();
        for (given, wanted) in
            expected["voices"].as_array().unwrap().iter().zip(expected["described"].as_array().unwrap())
        {
            assert_eq!(json!(voice(given).unwrap()), *wanted);
        }
    }

    #[tokio::test]
    async fn a_sentence_is_paid_once_and_waits_its_turn() {
        let sound = r#"{"audio_base64": "bXAz", "alignment": null}"#;
        let answers = vec![answer("429 Too Many Requests", "", "{}"), answer("200 OK", "character-cost: 7\r\n", sound)];
        let (eleven, served) = server(answers).await;
        let spoken = eleven.speak("key", "abc", "Xin chào", "vi").await.unwrap();
        assert_eq!(spoken, Spoken { sound: b"mp3".to_vec(), words: vec![], credits: 7 });
        let asked = served.await.unwrap();
        assert!(asked[1].starts_with("POST /v1/text-to-speech/abc/with-timestamps?output_format=mp3_44100_128 "));
        assert!(matches!(eleven.speak("key", "../user", "a", "vi").await, Err(Error::BadVoice(_))));
    }

    #[tokio::test]
    async fn a_key_that_may_only_read_aloud_is_accepted() {
        let key = "a".repeat(32);
        let limited = answer("401 Unauthorized", "", r#"{"detail": {"status": "missing_permissions"}}"#);
        let answers = vec![limited, answer("401 Unauthorized", "", "{}"), answer("503 Unavailable", "", "")];
        let (eleven, _served) = server(answers).await;
        eleven.check(&key).await.unwrap();
        assert!(matches!(eleven.check(&key).await, Err(Error::KeyRejected)));
        assert!(matches!(eleven.check(&key).await, Err(Error::ElevenLabsBroken(503))));
        assert!(matches!(eleven.check("short").await, Err(Error::BadKey)));
    }
}
