//! How much of a sentence was heard in a recording of it.

use takeworks_cut::{plain, shared};

/// How much a name in the middle of a sentence counts. The recognizer often spells foreign names its own way.
const NAME: f64 = 0.25;

/// Compares a sentence with the words that were heard. The score goes from 0 to 1; the words are those that were missed.
pub fn score(text: &str, heard: &[String], is_vietnamese: bool) -> (f64, Vec<String>) {
    let words: Vec<&str> = text.split_whitespace().filter(|word| !plain(word).is_empty()).collect();
    let heard: Vec<String> = heard.iter().flat_map(|word| spell(plain(word), is_vietnamese)).collect();
    let wanted: Vec<String> = words.iter().map(|word| plain(word)).collect();
    let mut found = vec![false; words.len()];
    for (at, _, length) in shared(&wanted, &heard) {
        found[at..at + length].fill(true);
    }
    let weight = |(i, word): (usize, &&str)| {
        if i > 0 && word.chars().next().is_some_and(char::is_uppercase) { NAME } else { 1.0 }
    };
    let weights: Vec<f64> = words.iter().enumerate().map(weight).collect();
    let extra = heard.len().saturating_sub(words.len() + 2) as f64 * 0.5;
    let good: f64 = weights.iter().zip(&found).filter(|(_, found)| **found).map(|(weight, _)| weight).sum();
    let all = weights.iter().sum::<f64>() + extra;
    let missed = words.iter().zip(&found).filter(|(_, found)| !**found).map(|(word, _)| (*word).to_owned()).collect();
    // no words at all add up to -0
    let score = if good > 0.0 { good / all } else { 0.0 };
    (format!("{score:.3}").parse().unwrap_or(score), missed)
}

/// The recognizer writes numbers in digits, the script in words: "30" becomes "ba mươi".
fn spell(word: String, is_vietnamese: bool) -> Vec<String> {
    const DIGITS: [&str; 10] = ["không", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín"];
    let number = Some(&word).filter(|word| is_vietnamese && word.bytes().all(|b| b.is_ascii_digit()));
    let Some(number) = number.and_then(|word| word.parse::<usize>().ok()).filter(|number| *number < 100) else {
        return vec![word];
    };
    let (tens, ones) = (number / 10, number % 10);
    let mut said = match tens {
        0 => return vec![DIGITS[ones].to_owned()],
        1 => vec!["mười"],
        _ => vec![DIGITS[tens], "mươi"],
    };
    match ones {
        0 => {}
        1 if tens > 1 => said.push("mốt"),
        5 => said.push("lăm"),
        _ => said.push(DIGITS[ones]),
    }
    said.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    #[test]
    fn scores_are_those_of_python() {
        let cases: Value = serde_json::from_str(include_str!("../tests/fixtures/takes.json")).unwrap();
        for case in cases["scores"].as_array().unwrap() {
            let heard: Vec<String> = serde_json::from_value(case["heard"].clone()).unwrap();
            let (points, missed) = score(case["text"].as_str().unwrap(), &heard, case["lang"] == "vi");
            assert_eq!(
                (points, serde_json::json!(missed)),
                (case["score"].as_f64().unwrap(), case["miss"].clone()),
                "{case}"
            );
        }
        for (number, said) in cases["numbers"].as_object().unwrap() {
            assert_eq!(serde_json::json!(spell(number.clone(), true)), *said);
        }
        let nothing = score("Một hai", &["gì".into()], true).0;
        assert!(nothing == 0.0 && nothing.is_sign_positive());
        assert_eq!(score("...", &[], true), (0.0, vec![]));
    }
}
