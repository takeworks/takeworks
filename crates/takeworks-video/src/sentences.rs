//! Splits a narration into sentences.

/// Sentences of a narration: after every `.`, `?` or `!` that is followed by a space. Dashes used
/// as pauses become commas, because the voices read them better.
pub fn split_sentences(text: &str) -> Vec<String> {
    let mut sentences = vec![String::new()];
    for word in text.replace('—', ",").split_whitespace() {
        if sentences.last().is_some_and(|sentence| sentence.ends_with(['.', '?', '!'])) {
            sentences.push(String::new());
        }
        if let Some(sentence) = sentences.last_mut() {
            if !sentence.is_empty() {
                sentence.push(' ');
            }
            sentence.push_str(word);
        }
    }
    sentences.retain(|sentence| !sentence.is_empty());
    sentences
}
