//! JSON text laid out the way the app has always written it.
//!
//! Two things depend on the exact text: keys made by hashing it, which old videos still carry, and
//! the prompts, where a changed space would change what the agents are told.

use std::io;

use serde::Serialize;
use serde_json::ser::{Formatter, Serializer};

/// One line, with a space after every comma and colon.
struct Spaced;

impl Formatter for Spaced {
    fn begin_array_value<W: ?Sized + io::Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
        if first { Ok(()) } else { out.write_all(b", ") }
    }

    fn begin_object_key<W: ?Sized + io::Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
        if first { Ok(()) } else { out.write_all(b", ") }
    }

    fn begin_object_value<W: ?Sized + io::Write>(&mut self, out: &mut W) -> io::Result<()> {
        out.write_all(b": ")
    }
}

/// `value` on one line: `{"a": 1, "b": [2, 3]}`.
///
/// ```
/// assert_eq!(takeworks_video::json::spaced(&serde_json::json!({"a": [1, 2]})), r#"{"a": [1, 2]}"#);
/// ```
pub fn spaced(value: &impl Serialize) -> String {
    let mut out = Vec::new();
    // plain data written to memory cannot fail
    value.serialize(&mut Serializer::with_formatter(&mut out, Spaced)).unwrap_or_default();
    String::from_utf8(out).unwrap_or_default()
}
