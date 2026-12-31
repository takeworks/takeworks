//! When a picture or a video was taken.

use std::{fs::File, io::BufReader, path::Path, sync::LazyLock};

use exif::{In, Reader, Tag, Value};
use regex::Regex;

/// Cameras write `2026:03:14 09:30:00`, videos `2026-03-14T09:30:00Z`.
static STAMP: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{4})[:-](\d{2})[:-](\d{2})(?:[T ](\d{2}):(\d{2}))?").unwrap());
/// Phones and chat apps put the day in the name: `IMG_20260314_093000`, `Screenshot 2026-03-14 at 9.30`.
static IN_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|\D)(20\d{2})([-_.]?)(\d{2})[-_.]?(\d{2})(?:\D|$)").unwrap());

/// `2026-03-14 09:30`, or only the day. `None` for what no camera wrote, such as the start of 1904 or 1970.
pub(crate) fn moment(stamp: &str) -> Option<String> {
    let found = STAMP.captures(stamp.trim())?;
    let day = day(&found[1], &found[2], &found[3])?;
    Some(match (found.get(4), found.get(5)) {
        (Some(hour), Some(minute)) => format!("{day} {}:{}", hour.as_str(), minute.as_str()),
        _ => day,
    })
}

fn day(year: &str, month: &str, day: &str) -> Option<String> {
    let number = |text: &str| text.parse::<u32>().unwrap_or_default();
    let is_real = number(year) > 1980 && (1..=12).contains(&number(month)) && (1..=31).contains(&number(day));
    is_real.then(|| format!("{year}-{month}-{day}"))
}

/// What the camera wrote into a picture.
pub(crate) fn of_picture(path: &Path) -> Option<String> {
    let mut reader = Reader::new();
    // photos that went through an editor often have a small mistake after the date
    let about = reader.continue_on_error(true).read_from_container(&mut BufReader::new(File::open(path).ok()?));
    let about = about.or_else(|e| e.distill_partial_result(|_| ())).ok()?;
    [Tag::DateTimeOriginal, Tag::DateTimeDigitized].iter().find_map(|tag| {
        match &about.get_field(*tag, In::PRIMARY)?.value {
            Value::Ascii(texts) => moment(std::str::from_utf8(texts.first()?).ok()?),
            _ => None,
        }
    })
}

/// The day in a file name. The day a file was copied is never used, because it says nothing about the picture.
pub(crate) fn in_name(name: &str) -> Option<String> {
    let found = IN_NAME.captures(name)?;
    day(&found[1], &found[3], &found[4])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The start of a photo as a camera writes it: only the part with the date.
    #[test]
    fn the_date_in_a_photo_is_read() {
        let mut photo = b"\xff\xd8\xff\xe1\x00\x44Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x87\x69\0\x04\0\0\0\x01\0\0\0\x1a\0\0\0\0\0\x01\x90\x03\0\x02\0\0\0\x14\0\0\0\x28".to_vec();
        photo.extend(b"2026:07:14 11:30:00\0\xff\xd9");
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), photo).unwrap();
        assert_eq!(of_picture(file.path()).as_deref(), Some("2026-07-14 11:30"));
    }

    #[test]
    fn days_are_read_and_nonsense_is_not() {
        assert_eq!(moment("2026:03:14 09:30:12").as_deref(), Some("2026-03-14 09:30"));
        assert_eq!(moment("2026-03-14T09:30:00.000000Z").as_deref(), Some("2026-03-14 09:30"));
        assert_eq!(moment("1904-01-01T00:00:00Z"), None);
        assert_eq!(moment("0000:00:00 00:00:00"), None);
        assert_eq!(in_name("IMG_20260314_093000.jpg").as_deref(), Some("2026-03-14"));
        assert_eq!(in_name("Screenshot 2026-03-14 at 9.30.png").as_deref(), Some("2026-03-14"));
        assert_eq!(in_name("order 2026991234.png"), None);
        assert_eq!(in_name("IMG_7903.MOV"), None);
    }
}
