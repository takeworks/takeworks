//! Turns an English sentence into the signs the voice reads. Follows misaki (hexgrad, Apache-2.0).

use std::{path::Path, sync::LazyLock};

use fancy_regex::Regex;

use super::{
    guess::Guess,
    lexicon::{Lexicon, Next, Query, is_money},
    stress::{self, STRONG, is_vowel},
    tagger::Tagger,
    words::Rules,
};
use crate::Result;

/// Everything needed to read English text.
#[derive(Debug)]
pub struct Reader {
    rules: Rules,
    tagger: Tagger,
    guess: Guess,
}

/// A word with what it is in its sentence.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tagged {
    /// The text as written.
    pub text: String,
    /// What it is, "VBD" for a verb in the past.
    pub tag: String,
    /// The space behind it.
    pub space: bool,
}

/// A piece of a word, with its sounds once they are known.
#[derive(Clone, Debug, Default)]
struct Piece {
    text: String,
    tag: String,
    space: bool,
    sounds: Option<String>,
    currency: Option<String>,
    /// A 2 that is said as "to", as in "B2B".
    is_to: bool,
    /// Starts its group.
    first: bool,
    /// A space is said before it.
    apart: bool,
}

/// A mark that is a pause or a stop.
fn is_pause(sign: char) -> bool {
    ";:,.!?—…".contains(sign)
}

/// Marks inside words that are not said.
fn is_silent(sign: char) -> bool {
    "',-._‘’/".contains(sign)
}

static PIECES: LazyLock<Regex> = LazyLock::new(|| {
    let marks = r"^['‘’]+|\p{Lu}(?=\p{Lu}\p{Ll})|(?:^-)?(?:\d?[,.]?\d)+|[-_]+|['‘’]{2,}|\p{L}*?(?:['‘’]\p{L})*?\p{Ll}(?=\p{Lu})";
    Regex::new(&format!(r"{marks}|\p{{L}}+(?:['‘’]\p{{L}})*|[^-_\p{{L}}'‘’\d]|['‘’]+$")).expect("a fixed pattern")
});
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[([^\]]+)\]\([^)]*\)").expect("a fixed pattern"));

impl Reader {
    /// Opens the files of the reader.
    pub fn open(folder: &Path) -> Result<Self> {
        Ok(Self {
            rules: Rules::open(&folder.join("tokenizer"))?,
            tagger: Tagger::open(folder)?,
            guess: Guess::open(&folder.join("guess.npz"))?,
        })
    }

    /// The words of a text and what they are.
    pub fn words(&self, text: &str) -> Vec<Tagged> {
        let text = LINK.replace_all(text.trim_start(), "$1");
        let words = self.rules.words(&text);
        let tags = self.tagger.tags(&words);
        words
            .iter()
            .zip(tags)
            .map(|(word, tag)| Tagged { text: word.text.clone(), tag: tag.to_owned(), space: word.space })
            .collect()
    }

    /// How an unknown word may sound.
    pub fn guess(&self, word: &str) -> String {
        self.guess.sounds(word)
    }

    /// The signs of a text.
    pub fn sounds(&self, text: &str, lexicon: &Lexicon) -> String {
        sounds(&self.words(text), lexicon, |word| self.guess(word))
    }
}

/// The signs of a sentence whose words are known. `guess` reads what no dictionary has.
pub fn sounds(words: &[Tagged], lexicon: &Lexicon, guess: impl Fn(&str) -> String) -> String {
    let mut groups = groups(words);
    let mut next = Next::default();
    for group in groups.iter_mut().rev() {
        match group.as_mut_slice() {
            [piece] => {
                if piece.sounds.is_none() {
                    piece.sounds = lexicon.sounds(&piece.query(), next).or_else(|| Some(guess(&piece.text)));
                }
                next = after(next, piece.sounds.as_deref().unwrap_or_default(), piece);
            }
            pieces => next = read_group(pieces, lexicon, next, &guess),
        }
    }
    let mut said = String::new();
    for group in groups {
        let mut whole = String::new();
        for piece in &group {
            let sounds = piece.sounds.as_deref().unwrap_or_default();
            if piece.apart && !sounds.is_empty() && !whole.is_empty() && !whole.ends_with(char::is_whitespace) {
                whole.push(' ');
            }
            whole.push_str(sounds);
        }
        said.push_str(&whole.replace('ɾ', "T").replace('ʔ', "t"));
        if group.last().is_some_and(|piece| piece.space) {
            said.push(' ');
        }
    }
    said
}

impl Piece {
    fn query(&self) -> Query<'_> {
        Query {
            text: if self.is_to { "to" } else { &self.text },
            tag: &self.tag,
            currency: self.currency.as_deref(),
            first: self.first,
        }
    }

    fn is_settled(&self) -> bool {
        self.is_to || self.sounds.is_some()
    }
}

/// What the word before will find behind it.
fn after(next: Next, sounds: &str, piece: &Piece) -> Next {
    let is_sound = |sign: &char| is_vowel(*sign) || is_pause(*sign) || "bdfhjklmnpstvwzðŋɡɹɾʃʒʤʧθ".contains(*sign);
    let vowel = sounds.chars().find(is_sound).map_or(next.vowel, |sign| (!is_pause(sign)).then(|| is_vowel(sign)));
    let to =
        matches!(piece.text.as_str(), "to" | "To") || (piece.text == "TO" && matches!(piece.tag.as_str(), "TO" | "IN"));
    Next { vowel, to }
}

/// Several pieces as one word. Its tag is that of the piece with the most and largest letters.
fn joined(pieces: &[Piece]) -> Piece {
    let size = |piece: &Piece| piece.text.chars().map(|c| if c.to_lowercase().eq([c]) { 1 } else { 2 }).sum::<usize>();
    let main = pieces.iter().reduce(|best, piece| if size(piece) > size(best) { piece } else { best });
    Piece {
        text: text_of(pieces),
        tag: main.map(|piece| piece.tag.clone()).unwrap_or_default(),
        currency: pieces.iter().filter_map(|piece| piece.currency.clone()).max(),
        first: pieces.first().is_some_and(|piece| piece.first),
        ..Piece::default()
    }
}

fn text_of(pieces: &[Piece]) -> String {
    let mut text = String::new();
    for (at, piece) in pieces.iter().enumerate() {
        text.push_str(&piece.text);
        if piece.space && at + 1 < pieces.len() {
            text.push(' ');
        }
    }
    text
}

/// Finds the longest known parts of a word made of several pieces, from its end to its start.
fn read_group(pieces: &mut [Piece], lexicon: &Lexicon, mut next: Next, guess: &impl Fn(&str) -> String) -> Next {
    let (mut left, mut right) = (0, pieces.len());
    while left < right {
        let part = &pieces[left..right];
        let word = (!part.iter().any(Piece::is_settled)).then(|| joined(part));
        if let Some((word, sounds)) =
            word.and_then(|word| lexicon.sounds(&word.query(), next).map(|sounds| (word, sounds)))
        {
            next = after(next, &sounds, &word);
            pieces[left + 1..right].iter_mut().for_each(|piece| piece.sounds = Some(String::new()));
            pieces[left].sounds = Some(sounds);
            (right, left) = (left, 0);
            continue;
        }
        if left + 1 < right {
            left += 1;
            continue;
        }
        right -= 1;
        left = 0;
        let piece = &mut pieces[right];
        if piece.sounds.is_some() {
            continue;
        }
        if !piece.text.chars().all(is_silent) {
            let whole = guess(&text_of(pieces));
            pieces.iter_mut().for_each(|piece| piece.sounds = Some(String::new()));
            pieces[0].sounds = Some(whole);
            return next;
        }
        piece.sounds = Some(String::new());
    }
    settle(pieces);
    next
}

/// Decides whether the parts are said as one word or apart, and keeps one part louder than the others.
fn settle(pieces: &mut [Piece]) {
    let text = text_of(pieces);
    let mut kinds = text
        .chars()
        .filter(|c| !is_silent(*c))
        .map(|c| if c.is_alphabetic() { 0 } else { 1 + u8::from(!c.is_ascii_digit()) });
    let first = kinds.next();
    let apart = text.contains([' ', '/']) || kinds.any(|kind| Some(kind) != first);
    let last = pieces.len() - 1;
    for (at, piece) in pieces.iter_mut().enumerate() {
        if piece.sounds.is_some() {
            piece.apart = at > 0 && apart;
        } else if at == last && piece.text.chars().count() == 1 && piece.text.chars().all(is_pause) {
            piece.sounds = Some(piece.text.clone());
        } else if piece.text.chars().all(is_silent) {
            piece.sounds = Some(String::new());
        }
    }
    if apart {
        return;
    }
    let mut parts: Vec<(bool, usize, usize)> = Vec::new();
    for (at, piece) in pieces.iter().enumerate() {
        if let Some(sounds) = piece.sounds.as_deref().filter(|sounds| !sounds.is_empty()) {
            parts.push((sounds.contains(STRONG), stress::weight(sounds), at));
        }
    }
    let soften =
        |piece: &mut Piece| piece.sounds = piece.sounds.as_deref().map(|sounds| stress::apply(sounds, Some(-0.5)));
    if let [(_, _, one), (_, _, two)] = parts[..]
        && pieces[one].text.chars().count() == 1
    {
        return soften(&mut pieces[two]);
    }
    if parts.len() < 2 || parts.iter().filter(|part| part.0).count() <= parts.len().div_ceil(2) {
        return;
    }
    parts.sort_unstable();
    for (_, _, at) in &parts[..parts.len() / 2] {
        soften(&mut pieces[*at]);
    }
}

/// Cuts the words into pieces and puts pieces without a space between them into one group.
fn groups(words: &[Tagged]) -> Vec<Vec<Piece>> {
    // a group stays open for the next piece until a space or a mark ends it
    let mut groups: Vec<(Vec<Piece>, bool)> = Vec::new();
    let mut currency: Option<String> = None;
    for (at, word) in words.iter().enumerate() {
        let texts: Vec<&str> = PIECES.find_iter(&word.text).flatten().map(|found| found.as_str()).collect();
        for (index, text) in texts.iter().copied().enumerate() {
            let is_last = index + 1 == texts.len();
            let mut piece = Piece {
                text: text.to_owned(),
                tag: word.tag.clone(),
                space: is_last && word.space,
                first: true,
                ..Piece::default()
            };
            let tag = word.tag.as_str();
            if tag == "$" && is_money(text) {
                currency = Some(text.to_owned());
                piece.sounds = Some(String::new());
            } else if tag == ":" && matches!(text, "-" | "–") {
                piece.sounds = Some("—".to_owned());
            } else if is_mark(tag) && !text.chars().all(|c| c.is_ascii_alphabetic()) {
                piece.sounds = Some(mark(tag, text));
            } else if currency.is_some() {
                if tag != "CD" {
                    currency = None;
                } else if is_last && words.get(at + 1).is_none_or(|next| next.tag != "CD") {
                    piece.currency.clone_from(&currency);
                }
            } else if index > 0 && !is_last && text == "2" {
                let before = texts[index - 1].chars().last();
                let behind = texts[index + 1].chars().next();
                piece.is_to = [before, behind].into_iter().all(|c| c.is_some_and(char::is_alphabetic));
            }
            if piece.is_settled() {
                groups.push((vec![piece], false));
                continue;
            }
            match groups.last_mut().filter(|(group, open)| *open && group.last().is_some_and(|last| !last.space)) {
                Some((group, _)) => {
                    piece.first = false;
                    group.push(piece);
                }
                None => {
                    let open = !piece.space;
                    groups.push((vec![piece], open));
                }
            }
        }
    }
    groups.into_iter().map(|(group, _)| group).collect()
}

fn is_mark(tag: &str) -> bool {
    matches!(tag, "." | "," | "-LRB-" | "-RRB-" | "``" | "\"\"" | "''" | ":" | "$" | "#" | "NFP")
}

/// How the voice reads a mark. Marks it does not know are left out.
fn mark(tag: &str, text: &str) -> String {
    match tag {
        "-LRB-" => "(".to_owned(),
        "-RRB-" => ")".to_owned(),
        "``" => "“".to_owned(),
        "\"\"" | "''" => "”".to_owned(),
        _ => text.chars().filter(|c| is_pause(*c) || "\"“”".contains(*c)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{super::lexicon::Accent, *};

    #[test]
    fn sentences_sound_as_in_python() {
        let expected: Value = serde_json::from_str(include_str!("../../tests/fixtures/english.json")).unwrap();
        let words = |name: &str| expected["words"][name].clone();
        let american = Lexicon::new(Accent::American, words("us_gold"), words("us_silver")).unwrap();
        let british = Lexicon::new(Accent::British, words("gb_gold"), words("gb_silver")).unwrap();
        let guess = |word: &str| {
            expected["guesses"][word].as_str().unwrap_or_else(|| panic!("nobody asked for {word}")).to_owned()
        };
        let mut different = Vec::new();
        for line in expected["lines"].as_array().unwrap() {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let tagged = |token: &Value| Tagged { text: text(&token[0]), tag: text(&token[1]), space: token[2] == " " };
            let tokens: Vec<Tagged> = line["tokens"].as_array().unwrap().iter().map(tagged).collect();
            for (name, lexicon) in [("us", &american), ("gb", &british)] {
                let found = sounds(&tokens, lexicon, guess);
                if found != line[name] {
                    different.push(format!(
                        "{}\n  expected {}\n  found    {found}",
                        line["text"],
                        line[name].as_str().unwrap()
                    ));
                }
            }
        }
        assert!(different.is_empty(), "{} lines\n{}", different.len(), different.join("\n"));
    }
}
