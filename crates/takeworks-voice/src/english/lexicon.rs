//! Looks up how English words, numbers and prices sound. Follows misaki (hexgrad, Apache-2.0), whose sounds the voice was taught with.

use std::{collections::HashMap, path::Path, sync::LazyLock};

use fancy_regex::Regex;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use super::{
    numbers,
    stress::{self, LIGHT, STRONG},
};
use crate::{
    Result,
    files::{damaged, json},
};

/// American or British English.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    /// As in the United States.
    American,
    /// As in England.
    British,
}

/// What comes after a word, because "the" and "to" sound different with it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Next {
    /// Whether the next sound is a vowel. Nothing before a pause.
    pub vowel: Option<bool>,
    /// Whether the next word is "to".
    pub to: bool,
}

/// A word or a joined group of words to look up.
#[derive(Clone, Debug, Default)]
pub struct Query<'a> {
    /// The text.
    pub text: &'a str,
    /// What it is in its sentence.
    pub tag: &'a str,
    /// The sign of the money it counts, "$" for example.
    pub currency: Option<&'a str>,
    /// Whether it starts its group.
    pub first: bool,
}

/// How a word sounds, always the same or by what it is in its sentence.
#[derive(Debug)]
enum Entry {
    Always(String),
    ByTag(HashMap<String, Option<String>>),
}

/// The dictionaries of one accent.
#[derive(Debug)]
pub struct Lexicon {
    accent: Accent,
    checked: HashMap<String, Entry>,
    unchecked: HashMap<String, Entry>,
}

static DOUBLED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([bcdgklmnprstvxz])\1ing$|cking$").expect("a fixed pattern"));

/// Vowels after which Americans say "t" like a quick "d".
const SOFTENING: &str = "AIOWYiuæɑəɛɪɹʊʌ";
const ORDINAL_ENDS: [&str; 4] = ["st", "nd", "rd", "th"];

/// The names of a currency and its small coin.
fn money(sign: &str) -> Option<(&'static str, &'static str)> {
    match sign {
        "$" => Some(("dollar", "cent")),
        "£" => Some(("pound", "pence")),
        "€" => Some(("euro", "cent")),
        _ => None,
    }
}

/// Whether the sign stands for money the voice can name.
pub fn is_money(sign: &str) -> bool {
    money(sign).is_some()
}

fn symbol(text: &str) -> Option<&'static str> {
    match text {
        "%" => Some("percent"),
        "&" => Some("and"),
        "+" => Some("plus"),
        "@" => Some("at"),
        _ => None,
    }
}

/// Whether the text is made of the digits 0 to 9 only.
pub fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn is_letters(text: &str) -> bool {
    !text.is_empty() && text.chars().all(char::is_alphabetic)
}

fn is_plain(text: &str) -> bool {
    text.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || c == '-')
}

fn is_upper(text: &str) -> bool {
    text == text.to_uppercase()
}

fn is_lower(text: &str) -> bool {
    text == text.to_lowercase()
}

/// The text without its first letter.
fn tail(text: &str) -> &str {
    text.chars().next().map_or("", |first| &text[first.len_utf8()..])
}

/// The first letter large, the others small.
fn capitalized(text: &str) -> String {
    let rest = tail(text);
    text[..text.len() - rest.len()].to_uppercase() + &rest.to_lowercase()
}

fn kind(tag: &str) -> &str {
    match tag {
        _ if tag.starts_with("VB") => "VERB",
        _ if tag.starts_with("NN") => "NOUN",
        _ if tag.starts_with("ADV") || tag.starts_with("RB") => "ADV",
        _ if tag.starts_with("ADJ") || tag.starts_with("JJ") => "ADJ",
        _ => tag,
    }
}

impl Lexicon {
    /// Opens the two dictionaries of an accent.
    pub fn open(folder: &Path, accent: Accent) -> Result<Self> {
        let name = if accent == Accent::British { "gb" } else { "us" };
        let read = |which: &str| {
            let path = folder.join(format!("{name}_{which}.json"));
            entries(json(&path)?).ok_or_else(|| damaged(&path, "it is not a dictionary"))
        };
        Ok(Self { accent, checked: read("gold")?, unchecked: read("silver")? })
    }

    /// Dictionaries that are already in memory.
    pub fn new(accent: Accent, checked: Value, unchecked: Value) -> Option<Self> {
        Some(Self { accent, checked: entries(checked)?, unchecked: entries(unchecked)? })
    }

    /// How the word sounds, or nothing when no rule knows it.
    pub fn sounds(&self, query: &Query, next: Next) -> Option<String> {
        let word: String = query.text.replace(['‘', '’'], "'").nfkc().collect();
        let wish = if is_lower(&word) { None } else { Some(if is_upper(&word) { 2.0 } else { 0.5 }) };
        if let Some(sounds) = self.word(&word, query.tag, wish, next) {
            let name = query.currency.and_then(money).and_then(|(name, _)| self.plural(name));
            return Some(name.map_or_else(|| sounds.clone(), |name| format!("{sounds} {name}")));
        }
        is_number(&word, query.first).then(|| self.number(&word, query))?
    }

    fn checked(&self, word: &str) -> Option<&Entry> {
        with_either_case(&self.checked, word)
    }

    fn unchecked(&self, word: &str) -> Option<&Entry> {
        with_either_case(&self.unchecked, word)
    }

    fn known(&self, word: &str) -> bool {
        if self.checked(word).is_some() || symbol(word).is_some() || self.unchecked(word).is_some() {
            return true;
        }
        if !is_letters(word) || !is_plain(word) {
            return false;
        }
        word.len() == 1 || (is_upper(word) && self.checked(&word.to_lowercase()).is_some()) || is_upper(tail(word))
    }

    /// Reads a word letter by letter, the last one loudest.
    fn letters(&self, word: &str) -> Option<String> {
        let mut sounds = String::new();
        for letter in word.chars().filter(|c| c.is_alphabetic()) {
            match self.checked(&letter.to_uppercase().to_string())? {
                Entry::Always(name) => sounds.push_str(name),
                Entry::ByTag(_) => return None,
            }
        }
        let sounds = stress::apply(&sounds, Some(0.0));
        Some(match sounds.rsplit_once(LIGHT) {
            Some((before, last)) => format!("{before}{STRONG}{last}"),
            None => sounds,
        })
    }

    fn look_up(&self, word: &str, tag: Option<&str>, wish: Option<f32>, next: Option<Next>) -> Option<String> {
        let lowered = (is_upper(word) && self.checked(word).is_none()).then(|| word.to_lowercase());
        let name = lowered.is_some() && tag == Some("NNP");
        let word = lowered.as_deref().unwrap_or(word);
        let entry = self.checked(word).or_else(|| if name { None } else { self.unchecked(word) });
        let sounds = entry.and_then(|entry| match entry {
            Entry::Always(sounds) => Some(sounds),
            Entry::ByTag(by_tag) => {
                let pause = next.is_some_and(|next| next.vowel.is_none()) && by_tag.contains_key("None");
                let tag = if pause { "None" } else { tag.unwrap_or_default() };
                by_tag.get(tag).or_else(|| by_tag.get(kind(tag))).or_else(|| by_tag.get("DEFAULT"))?.as_ref()
            }
        });
        if sounds.is_none_or(|sounds| name && !sounds.contains(STRONG))
            && let Some(letters) = self.letters(word)
        {
            return Some(letters);
        }
        sounds.map(|sounds| stress::apply(sounds, wish))
    }

    /// Short words whose sound depends on their neighbours.
    fn special(&self, word: &str, tag: &str, wish: Option<f32>, next: Next) -> Option<String> {
        let own = |word: &str, tag: Option<&str>| self.look_up(word, tag, None, None);
        if tag == "ADD" && matches!(word, "." | "/") {
            return self.look_up(if word == "." { "dot" } else { "slash" }, None, Some(-0.5), Some(next));
        }
        if let Some(name) = symbol(word) {
            return self.look_up(name, None, None, Some(next));
        }
        let shortened = word.trim_matches('.').contains('.') && is_letters(&word.replace('.', ""));
        if shortened && word.split('.').all(|part| part.chars().count() < 3) {
            return self.letters(word);
        }
        let noun = tag.starts_with("NN");
        let fixed = match word {
            "a" | "A" => {
                if tag == "DT" {
                    "ɐ"
                } else {
                    "ˈA"
                }
            }
            "am" | "Am" | "AM" if noun => return self.letters(word),
            "am" | "Am" | "AM" => {
                if next.vowel.is_none() || word != "am" || wish.is_some_and(|wish| wish > 0.0) {
                    return own("am", None);
                }
                "ɐm"
            }
            "AN" if noun => return self.letters(word),
            "an" | "An" | "AN" => "ɐn",
            "I" if tag == "PRP" => "ˌI",
            "by" | "By" | "BY" if kind(tag) == "ADV" => "bˈI",
            _ if matches!(word, "to" | "To") || (word == "TO" && matches!(tag, "TO" | "IN")) => match next.vowel {
                None => return own("to", None),
                Some(false) => "tə",
                Some(true) => "tʊ",
            },
            _ if matches!(word, "in" | "In") || (word == "IN" && tag != "NNP") => {
                if next.vowel.is_none() || tag != "IN" { "ˈɪn" } else { "ɪn" }
            }
            _ if matches!(word, "the" | "The") || (word == "THE" && tag == "DT") => {
                if next.vowel == Some(true) {
                    "ði"
                } else {
                    "ðə"
                }
            }
            _ if tag == "IN" && matches!(word.to_lowercase().as_str(), "vs" | "vs.") => {
                return self.look_up("versus", None, None, Some(next));
            }
            "used" | "Used" | "USED" => return own("used", (matches!(tag, "VBD" | "JJ") && next.to).then_some("VBD")),
            _ => return None,
        };
        Some(fixed.to_owned())
    }

    fn word(&self, word: &str, tag: &str, wish: Option<f32>, next: Next) -> Option<String> {
        if let Some(sounds) = self.special(word, tag, wish, next) {
            return Some(sounds);
        }
        let small = word.to_lowercase();
        let known = |word: &str| self.checked(word).is_some() || self.unchecked(word).is_some();
        let ending = |word: &str, wish: Option<f32>| {
            let end = self.with_s(word, tag, wish, Some(next)).or_else(|| self.with_ed(word, tag, wish, next));
            end.or_else(|| self.with_ing(word, tag, wish, next))
        };
        let written_large = word.chars().count() > 1 && is_letters(&word.replace('\'', "")) && word != small;
        let not_a_name = tag != "NNP" || word.chars().count() > 7;
        let whole = is_upper(word) || is_lower(tail(word));
        let as_small =
            written_large && not_a_name && !known(word) && whole && (known(&small) || ending(&small, wish).is_some());
        let word = if as_small { &small } else { word };
        if self.known(word) {
            return self.look_up(word, Some(tag), wish, Some(next));
        }
        if let Some(owner) = word.strip_suffix("s'").map(|stem| format!("{stem}'s")).filter(|word| self.known(word)) {
            return self.look_up(&owner, Some(tag), wish, Some(next));
        }
        if let Some(stem) = word.strip_suffix('\'').filter(|word| self.known(word)) {
            return self.look_up(stem, Some(tag), wish, Some(next));
        }
        let end = self.with_s(word, tag, wish, Some(next)).or_else(|| self.with_ed(word, tag, wish, next));
        end.or_else(|| self.with_ing(word, tag, Some(wish.unwrap_or(0.5)), next))
    }

    /// The short vowel in "wanted" and "buses".
    fn weak(&self) -> &'static str {
        if self.accent == Accent::British { "ɪ" } else { "ᵻ" }
    }

    fn add_s(&self, stem: &str) -> String {
        match stem.chars().last() {
            Some(last) if "ptkfθ".contains(last) => format!("{stem}s"),
            Some(last) if "szʃʒʧʤ".contains(last) => format!("{stem}{}z", self.weak()),
            _ => format!("{stem}z"),
        }
    }

    fn with_s(&self, word: &str, tag: &str, wish: Option<f32>, next: Option<Next>) -> Option<String> {
        let long = word.chars().count();
        let without = |end: &str| word.strip_suffix(end).filter(|_| long >= 3);
        let known = |stem: &&str| self.known(stem);
        let stem = without("s").filter(|stem| !stem.ends_with('s')).filter(known).map(str::to_owned);
        let stem = stem.or_else(|| without("'s").filter(known).map(str::to_owned));
        let stem = stem
            .or_else(|| without("es").filter(|stem| long > 4 && !stem.ends_with('i')).filter(known).map(str::to_owned));
        let stem = stem.or_else(|| {
            without("ies").filter(|_| long > 4).map(|stem| format!("{stem}y")).filter(|stem| self.known(stem))
        })?;
        Some(self.add_s(&self.look_up(&stem, Some(tag), wish, next)?))
    }

    fn plural(&self, unit: &str) -> Option<String> {
        self.with_s(&format!("{unit}s"), "", None, None)
    }

    fn add_ed(&self, stem: &str) -> String {
        let mut back = stem.chars().rev();
        let (last, before) = (back.next(), back.next());
        match last {
            Some(last) if "pkfθʃsʧ".contains(last) => format!("{stem}t"),
            Some('d') => format!("{stem}{}d", self.weak()),
            Some('t') if self.accent == Accent::British || before.is_none() => format!("{stem}ɪd"),
            Some('t') if before.is_some_and(|c| SOFTENING.contains(c)) => format!("{}ɾᵻd", &stem[..stem.len() - 1]),
            Some('t') => format!("{stem}ᵻd"),
            _ => format!("{stem}d"),
        }
    }

    fn with_ed(&self, word: &str, tag: &str, wish: Option<f32>, next: Next) -> Option<String> {
        let long = word.chars().count();
        let known = |stem: &&str| self.known(stem);
        let stem = word.strip_suffix('d').filter(|stem| long >= 4 && !stem.ends_with('d')).filter(known);
        let stem =
            stem.or_else(|| word.strip_suffix("ed").filter(|stem| long > 4 && !stem.ends_with('e')).filter(known))?;
        Some(self.add_ed(&self.look_up(stem, Some(tag), wish, Some(next))?))
    }

    fn add_ing(&self, stem: &str) -> Option<String> {
        let mut back = stem.chars().rev();
        let (last, before) = (back.next()?, back.next());
        if self.accent == Accent::British {
            return (!"əː".contains(last)).then(|| format!("{stem}ɪŋ"));
        }
        let soft = last == 't' && before.is_some_and(|c| SOFTENING.contains(c));
        Some(if soft { format!("{}ɾɪŋ", &stem[..stem.len() - 1]) } else { format!("{stem}ɪŋ") })
    }

    fn with_ing(&self, word: &str, tag: &str, wish: Option<f32>, next: Next) -> Option<String> {
        let long = word.chars().count();
        let bare = word.strip_suffix("ing").filter(|_| long >= 5)?;
        let stem = Some(bare).filter(|stem| long > 5 && self.known(stem)).map(str::to_owned);
        let stem = stem.or_else(|| Some(format!("{bare}e")).filter(|stem| self.known(stem)));
        let doubled = || long > 5 && DOUBLED.is_match(word).unwrap_or_default();
        let single = || bare.char_indices().last().map(|(at, _)| &bare[..at]).filter(|stem| self.known(stem));
        let stem = stem.or_else(|| doubled().then(single).flatten().map(str::to_owned))?;
        self.add_ing(&self.look_up(&stem, Some(tag), wish, Some(next))?)
    }

    /// Reads a number: a year, a price, a phone number or a plain amount.
    fn number(&self, word: &str, query: &Query) -> Option<String> {
        let end = word.trim_start_matches(|c: char| !(c.is_ascii_lowercase() || c == '\''));
        let suffix = if end.bytes().all(|b| b.is_ascii_lowercase() || b == b'\'') { end } else { "" };
        let word = &word[..word.len() - suffix.len()];
        let mut said: Vec<String> = Vec::new();
        let positive = word.strip_prefix('-');
        if positive.is_some() {
            said.extend(self.look_up("minus", None, None, None));
        }
        let word = positive.unwrap_or(word);
        let plain = word.replace(',', "");
        let say = |said: &mut Vec<String>, words: &str| {
            for name in words.split(|c: char| !c.is_ascii_lowercase()).filter(|name| !name.is_empty() && *name != "and")
            {
                said.extend(self.look_up(name, None, (name == "point").then_some(-2.0), None));
            }
        };
        let say_digits = |said: &mut Vec<String>, digits: &str| {
            for digit in digits.chars().filter_map(|c| c.to_digit(10)) {
                say(said, &numbers::cardinal(digit.into()));
            }
        };
        let ordinal = ORDINAL_ENDS.contains(&suffix);
        let money = query.currency.and_then(money);
        let whole = plain.parse::<u128>().ok();
        match whole {
            Some(n) if is_digits(word) && ordinal => say(&mut said, &numbers::ordinal(n)),
            Some(n) if positive.is_none() && word.len() == 4 && money.is_none() && is_digits(word) => {
                say(&mut said, &numbers::year(n))
            }
            _ if !query.first && !word.contains('.') => match (plain.as_bytes(), whole) {
                (_, None) | ([b'0', ..], _) | ([_, _, _, _, ..], _) => say_digits(&mut said, &plain),
                ([hundreds, tens, ones], Some(n)) if n % 100 != 0 => {
                    say_digits(&mut said, &char::from(*hundreds).to_string());
                    if *tens == b'0' {
                        said.extend(self.look_up("O", None, Some(-2.0), None));
                        say_digits(&mut said, &char::from(*ones).to_string());
                    } else {
                        say(&mut said, &numbers::cardinal(n % 100));
                    }
                }
                (_, Some(n)) => say(&mut said, &numbers::cardinal(n)),
            },
            _ if word.matches('.').count() > 1 || !query.first => {
                for part in plain.split('.').filter(|part| !part.is_empty()) {
                    let spelled = part.starts_with('0') || (part.len() != 2 && part.bytes().skip(1).any(|b| b != b'0'));
                    match part.parse() {
                        Ok(n) if !spelled => say(&mut said, &numbers::cardinal(n)),
                        _ => say_digits(&mut said, part),
                    }
                }
            }
            _ if money.is_some() && plain.split_once('.').is_none_or(|(_, cents)| cents.len() < 3) => {
                self.price(&mut said, &plain, money?, &say);
            }
            Some(n) => say(&mut said, &if ordinal { numbers::ordinal(n) } else { numbers::cardinal(n) }),
            None if plain.contains('.') => match plain.strip_prefix('.') {
                Some(part) => {
                    say(&mut said, "point");
                    say_digits(&mut said, part);
                }
                None => say(&mut said, &numbers::decimal(&plain)?),
            },
            None => say_digits(&mut said, &plain),
        }
        if said.is_empty() {
            return None;
        }
        let said = said.join(" ");
        match suffix {
            "s" | "'s" => Some(self.add_s(&said)),
            "ed" | "'d" => Some(self.add_ed(&said)),
            "ing" => self.add_ing(&said),
            _ => Some(said),
        }
    }

    /// "five dollars and ninety-nine cents"
    fn price(
        &self,
        said: &mut Vec<String>,
        amount: &str,
        (coin, small): (&str, &str),
        say: &impl Fn(&mut Vec<String>, &str),
    ) {
        let count = |text: &str| text.parse::<u128>().unwrap_or_default();
        let (whole, cents) =
            amount.split_once('.').map_or((count(amount), None), |(whole, cents)| (count(whole), Some(count(cents))));
        let mut parts = vec![(whole, coin)];
        match cents {
            Some(cents) if cents > 0 && whole == 0 => parts = vec![(cents, small)],
            Some(cents) if cents > 0 => parts.push((cents, small)),
            _ => {}
        }
        for (at, (number, unit)) in parts.into_iter().enumerate() {
            if at > 0 {
                said.extend(self.look_up("and", None, None, None));
            }
            say(said, &numbers::cardinal(number));
            said.extend(if number != 1 && unit != "pence" {
                self.plural(unit)
            } else {
                self.look_up(unit, None, None, None)
            });
        }
    }
}

fn entries(file: Value) -> Option<HashMap<String, Entry>> {
    let Value::Object(words) = file else { return None };
    let entry = |value: Value| match value {
        Value::String(sounds) => Some(Entry::Always(sounds)),
        Value::Object(by_tag) => Some(Entry::ByTag(
            by_tag.into_iter().map(|(tag, sounds)| (tag, sounds.as_str().map(str::to_owned))).collect(),
        )),
        _ => None,
    };
    words.into_iter().map(|(word, value)| Some((word, entry(value)?))).collect()
}

/// A word as it is, or with its first letter large or small instead.
fn with_either_case<'a>(words: &'a HashMap<String, Entry>, word: &str) -> Option<&'a Entry> {
    if let Some(entry) = words.get(word) {
        return Some(entry);
    }
    if word.chars().count() < 2 {
        return None;
    }
    let small = word.to_lowercase();
    let large = capitalized(&small);
    let other = if word == small {
        large
    } else if word == large {
        small
    } else {
        return None;
    };
    words.get(&other)
}

/// Whether the text is a number, which may end in "th", "s" or "'d".
fn is_number(word: &str, first: bool) -> bool {
    if !word.bytes().any(|b| b.is_ascii_digit()) {
        return false;
    }
    let word = ["ing", "'d", "ed", "'s", "st", "nd", "rd", "th", "s"]
        .iter()
        .find_map(|end| word.strip_suffix(end))
        .unwrap_or(word);
    let word = if first { word.strip_prefix('-').unwrap_or(word) } else { word };
    word.bytes().all(|b| b.is_ascii_digit() || b == b',' || b == b'.')
}
