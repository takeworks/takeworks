//! Questions a user answers with a click, and calls to the user's own tools.

use serde_json::Value;

use crate::video::lenient;

lenient! {
    /// A question that waits for a click.
    pub struct Request {
        /// Names it, so that a late click does not answer the next one.
        pub code: String,
        /// `voice`, `first_voice` or `tools`.
        #[serde(rename = "type")]
        pub kind: String,
        /// Seconds since 1970.
        #[serde(rename = "t")]
        pub at: f64,
        /// The voice or the tool.
        pub name: Option<String>,
        /// The id of the voice.
        pub voice: Option<String>,
        /// ElevenLabs credits it may cost.
        pub credit: Option<usize>,
        /// The program that asked for the video.
        pub machine: Option<String>,
        /// The server of the tool.
        pub server: Option<String>,
        /// The name of that server.
        pub server_name: Option<String>,
        /// What the tool is given, to read.
        pub input: Option<String>,
        /// Server, tool and input: the same call asks only once.
        #[serde(rename = "locked")]
        pub call: Option<Value>,
        /// The answer.
        pub answered: Option<bool>,
    }
}

lenient! {
    /// A call to one of the user's own tools.
    pub struct ToolCall {
        /// The name of its server.
        pub server: String,
        /// The tool.
        pub name: String,
        /// What it was given, in short.
        pub input: String,
        /// Seconds since 1970.
        pub started: f64,
        /// Seconds since 1970.
        pub ended: Option<f64>,
        /// `running`, `done` or `failed`.
        pub st: String,
        /// What came back, in short.
        pub result: Option<String>,
    }
}
