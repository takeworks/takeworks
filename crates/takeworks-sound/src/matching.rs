//! Pairs up two lists of words that are nearly the same.

use std::collections::HashMap;

/// A stretch that both lists share: where it begins in each, and how many words it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shared {
    pub in_first: usize,
    pub in_second: usize,
    pub length: usize,
}

/// The longest shared stretch, then the longest ones before and after it, and so on (Ratcliff and
/// Obershelp). In order.
pub(crate) fn shared(first: &[String], second: &[String]) -> Vec<Shared> {
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, word) in second.iter().enumerate() {
        places.entry(word).or_default().push(i);
    }
    let mut found = Vec::new();
    let mut open = vec![((0, first.len()), (0, second.len()))];
    while let Some((a, b)) = open.pop() {
        let best = longest(first, &places, a, b);
        if best.length > 0 {
            open.push(((a.0, best.in_first), (b.0, best.in_second)));
            open.push(((best.in_first + best.length, a.1), (best.in_second + best.length, b.1)));
            found.push(best);
        }
    }
    found.sort_by_key(|shared| (shared.in_first, shared.in_second));
    found
}

/// The first of the longest stretches within both ranges.
fn longest(first: &[String], places: &HashMap<&str, Vec<usize>>, a: (usize, usize), b: (usize, usize)) -> Shared {
    let mut best = Shared { in_first: a.0, in_second: b.0, length: 0 };
    // length of the stretch that ends at each place of the second list
    let mut lengths: HashMap<usize, usize> = HashMap::new();
    for (i, word) in first.iter().enumerate().take(a.1).skip(a.0) {
        let mut now = HashMap::new();
        for &j in places.get(word.as_str()).into_iter().flatten().filter(|j| (b.0..b.1).contains(j)) {
            let length = 1 + j.checked_sub(1).and_then(|before| lengths.get(&before)).unwrap_or(&0);
            now.insert(j, length);
            if length > best.length {
                best = Shared { in_first: i + 1 - length, in_second: j + 1 - length, length };
            }
        }
        lengths = now;
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_both_lists_have() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let found = shared(&words("a b c d e f a b"), &words("x b c q e f a"));
        let found: Vec<_> = found.iter().map(|s| (s.in_first, s.in_second, s.length)).collect();
        assert_eq!(found, [(1, 1, 2), (4, 4, 3)]);
        assert!(shared(&words("a"), &words("b")).is_empty() && shared(&[], &[]).is_empty());
    }
}
