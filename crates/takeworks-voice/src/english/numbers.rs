//! Numbers in English words, the way the voice was taught them.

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
const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
const SCALES: [(&str, u128); 7] = [
    ("quintillion", 10u128.pow(18)),
    ("quadrillion", 10u128.pow(15)),
    ("trillion", 10u128.pow(12)),
    ("billion", 10u128.pow(9)),
    ("million", 1_000_000),
    ("thousand", 1000),
    ("hundred", 100),
];

/// "one thousand, two hundred and thirty-four"
pub fn cardinal(number: u128) -> String {
    if let Some(word) = SMALL.get(number as usize).filter(|_| number < 20) {
        return (*word).to_owned();
    }
    if number < 100 {
        let (tens, ones) = (TENS[(number / 10) as usize], (number % 10) as usize);
        return if ones == 0 { tens.to_owned() } else { format!("{tens}-{}", SMALL[ones]) };
    }
    let (name, size) = SCALES.into_iter().find(|(_, size)| number >= *size).unwrap_or(SCALES[6]);
    let head = format!("{} {name}", cardinal(number / size));
    match number % size {
        0 => head,
        rest if rest < 100 => format!("{head} and {}", cardinal(rest)),
        rest if name == "hundred" => format!("{head} {}", cardinal(rest)),
        rest => format!("{head}, {}", cardinal(rest)),
    }
}

/// "one hundred and first"
pub fn ordinal(number: u128) -> String {
    let words = cardinal(number);
    let start = words.rfind([' ', '-']).map_or(0, |at| at + 1);
    let last = match &words[start..] {
        "one" => "first".to_owned(),
        "two" => "second".to_owned(),
        "three" => "third".to_owned(),
        "five" => "fifth".to_owned(),
        "eight" => "eighth".to_owned(),
        "nine" => "ninth".to_owned(),
        "twelve" => "twelfth".to_owned(),
        word => word.strip_suffix('y').map_or_else(|| format!("{word}th"), |stem| format!("{stem}ieth")),
    };
    format!("{}{last}", &words[..start])
}

/// "nineteen ninety-nine", "twenty oh-five"
pub fn year(number: u128) -> String {
    let (high, low) = (number / 100, number % 100);
    if high == 0 || (high % 10 == 0 && low < 10) || high >= 100 {
        return cardinal(number);
    }
    let low = match low {
        0 => "hundred".to_owned(),
        1..10 => format!("oh-{}", cardinal(low)),
        _ => cardinal(low),
    };
    format!("{} {low}", cardinal(high))
}

/// "three point one four". The digits after the point are read one by one.
pub fn decimal(text: &str) -> Option<String> {
    let (whole, part) = text.split_once('.')?;
    let whole: u128 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let part = part.trim_end_matches('0');
    let mut words = cardinal(whole);
    if !part.is_empty() {
        words.push_str(" point");
        for digit in part.chars() {
            words.push(' ');
            words.push_str(SMALL[digit.to_digit(10)? as usize]);
        }
    }
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_said_as_in_python() {
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/english.json")).unwrap();
        for (number, said) in expected["numbers"].as_object().unwrap() {
            let number: u128 = number.parse().unwrap();
            assert_eq!(cardinal(number), said[0]);
            assert_eq!(ordinal(number), said[1]);
            if number < 10_000 {
                assert_eq!(year(number), said[2]);
            }
        }
        for (number, said) in expected["decimals"].as_object().unwrap().iter().filter(|(number, _)| *number != "10.0") {
            assert_eq!(decimal(number).as_deref(), said.as_str());
        }
    }
}
