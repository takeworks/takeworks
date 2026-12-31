//! Every way to write the numbers spoken in a narration as digits. A number on screen is only
//! allowed when the narration says it, and the narration spells numbers out.

use std::{collections::BTreeSet, sync::LazyLock};

use regex::Regex;

use crate::Language;

static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());
static THOUSANDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(\d),(\d)").unwrap());
static ENGLISH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[a-z]+|[.,;]").unwrap());

/// Digits already in the text, plus every number its words can mean: "nineteen fifty-eight" gives
/// 1958, "hai mươi lăm" gives 25.
pub fn spoken_numbers(text: &str, language: Language) -> BTreeSet<String> {
    let mut found: BTreeSet<String> = DIGITS.find_iter(text).map(|m| m.as_str().to_owned()).collect();
    match language {
        Language::English => english(text, &mut found),
        Language::Vietnamese => vietnamese(text, &mut found),
    }
    found
}

fn english_unit(word: &str) -> Option<u128> {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let small = SMALL.iter().position(|w| *w == word);
    small.or_else(|| TENS.iter().position(|w| *w == word).map(|i| (i + 2) * 10)).map(|n| n as u128)
}

fn english_scale(word: &str) -> Option<u128> {
    match word {
        "hundred" => Some(100),
        "thousand" => Some(1000),
        "million" => Some(1_000_000),
        "billion" => Some(1_000_000_000),
        _ => None,
    }
}

fn english_value(words: &[&str]) -> u128 {
    let (mut total, mut group) = (0_u128, 0_u128);
    for word in words {
        if let Some(n) = english_unit(word) {
            group = group.saturating_add(n);
        } else if *word == "hundred" {
            group = group.max(1).saturating_mul(100);
        } else if let Some(scale) = english_scale(word) {
            total = total.saturating_add(group.max(1).saturating_mul(scale));
            group = 0;
        }
    }
    total.saturating_add(group)
}

fn english(text: &str, found: &mut BTreeSet<String>) {
    let lower = text.to_lowercase();
    let lower = THOUSANDS.replace_all(&lower, "$1$2");
    let mut run: Vec<&str> = Vec::new();
    for word in ENGLISH_WORD.find_iter(&lower).map(|m| m.as_str()).chain(["."]) {
        if english_unit(word).is_some() || english_scale(word).is_some() {
            run.push(word);
            continue;
        }
        if word == "and" && !run.is_empty() {
            continue;
        }
        for start in 0..run.len() {
            for end in start + 1..=run.len() {
                found.insert(english_value(&run[start..end]).to_string());
                // years are said as two halves
                for middle in start + 1..end {
                    let (a, b) = (english_value(&run[start..middle]), english_value(&run[middle..end]));
                    if (10..=99).contains(&a) && (10..=99).contains(&b) {
                        found.insert(format!("{a}{b}"));
                    }
                }
            }
        }
        run.clear();
    }
}

fn vietnamese_digit(word: &str) -> Option<u128> {
    Some(match word {
        "không" | "linh" | "lẻ" => 0,
        "một" | "mốt" => 1,
        "hai" => 2,
        "ba" => 3,
        "bốn" | "tư" => 4,
        "năm" | "lăm" => 5,
        "sáu" => 6,
        "bảy" => 7,
        "tám" => 8,
        "chín" => 9,
        "mười" => 10,
        _ => return None,
    })
}

fn vietnamese_scale(word: &str) -> Option<u128> {
    Some(match word {
        "mươi" => 10,
        "trăm" => 100,
        "nghìn" | "ngàn" => 1000,
        "triệu" => 1_000_000,
        "tỷ" => 1_000_000_000,
        _ => return None,
    })
}

fn vietnamese_value(words: &[&str]) -> u128 {
    let (mut total, mut group, mut digit) = (0_u128, 0_u128, 0_u128);
    for word in words {
        if *word == "mười" {
            digit = 0;
            group = group.saturating_add(10);
        } else if let Some(n) = vietnamese_digit(word) {
            digit = n;
        } else if let Some(scale) = vietnamese_scale(word) {
            if scale < 1000 {
                group = group.saturating_add(digit.max(1) * scale);
            } else {
                total = total.saturating_add(group.saturating_add(digit).max(1).saturating_mul(scale));
                group = 0;
            }
            digit = 0;
        }
    }
    total.saturating_add(group).saturating_add(digit)
}

fn vietnamese(text: &str, found: &mut BTreeSet<String>) {
    let lower = text.to_lowercase();
    let words = lower.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|word| !word.is_empty());
    let mut run: Vec<&str> = Vec::new();
    for word in words.chain(["."]) {
        if vietnamese_digit(word).is_some() || vietnamese_scale(word).is_some() {
            run.push(word);
            continue;
        }
        for start in 0..run.len() {
            for end in start + 1..=run.len() {
                let part = &run[start..end];
                // read digit by digit
                let digits: Option<String> = part.iter().map(|w| vietnamese_digit(w).map(|n| n.to_string())).collect();
                found.extend(digits);
                found.insert(vietnamese_value(part).to_string());
            }
        }
        run.clear();
    }
}
