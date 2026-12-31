//! Moves the stress of a word: which syllable is said louder.

/// Before the loudest syllable.
pub const STRONG: char = 'ˈ';
/// Before a syllable that is a little louder.
pub const LIGHT: char = 'ˌ';

/// A vowel in the signs the voice reads.
pub fn is_vowel(sign: char) -> bool {
    "AIOQWYaiuæɑɒɔəɛɜɪʊʌᵻ".contains(sign)
}

/// Makes a word louder (above 0) or softer (below 0). Without a wish the word stays as it is.
pub fn apply(sounds: &str, wish: Option<f32>) -> String {
    let Some(wish) = wish else { return sounds.to_owned() };
    let (strong, light) = (sounds.contains(STRONG), sounds.contains(LIGHT));
    if wish < -1.0 {
        return sounds.replace([STRONG, LIGHT], "");
    }
    if wish == -1.0 || (wish <= 0.0 && strong) {
        return sounds.replace(LIGHT, "").replace(STRONG, "ˌ");
    }
    if (0.0..=1.0).contains(&wish) && !strong && !light {
        return put(LIGHT, sounds);
    }
    if wish >= 1.0 && !strong && light {
        return sounds.replace(LIGHT, "ˈ");
    }
    if wish > 1.0 && !strong && !light {
        return put(STRONG, sounds);
    }
    sounds.to_owned()
}

/// Puts the mark right before the first vowel.
fn put(mark: char, sounds: &str) -> String {
    match sounds.find(is_vowel) {
        Some(at) => format!("{}{mark}{}", &sounds[..at], &sounds[at..]),
        None => sounds.to_owned(),
    }
}

/// How long a word sounds. Double vowels and "ch" count twice.
pub fn weight(sounds: &str) -> usize {
    sounds.chars().map(|sign| if "AIOQWYʤʧ".contains(sign) { 2 } else { 1 }).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stress_moves_as_asked() {
        assert_eq!(apply("kˈæt", None), "kˈæt");
        assert_eq!(apply("kˈætˌɔ", Some(-2.0)), "kætɔ");
        assert_eq!(apply("kˈætˌɔ", Some(-0.5)), "kˌætɔ");
        assert_eq!(apply("kæt", Some(0.5)), "kˌæt");
        assert_eq!(apply("kˌæt", Some(2.0)), "kˈæt");
        assert_eq!(apply("kæt", Some(2.0)), "kˈæt");
        assert_eq!(apply("kt", Some(2.0)), "kt");
    }
}
