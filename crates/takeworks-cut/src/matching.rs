//! Finds what two lists have in common, in order: the longest shared stretch first, then the same to its left and right.

use std::{collections::HashMap, hash::Hash};

/// Shared stretches: where each starts in `a` and in `b`, and how long it is.
pub fn shared<T: Eq + Hash>(a: &[T], b: &[T]) -> Vec<(usize, usize, usize)> {
    let mut places: HashMap<&T, Vec<usize>> = HashMap::new();
    for (i, item) in b.iter().enumerate() {
        places.entry(item).or_default().push(i);
    }
    let (mut found, mut left) = (Vec::new(), vec![(0, a.len(), 0, b.len())]);
    while let Some((a0, a1, b0, b1)) = left.pop() {
        let (x, y, length) = longest(a, &places, (a0, a1), (b0, b1));
        if length > 0 {
            found.push((x, y, length));
            left.extend([(a0, x, b0, y), (x + length, a1, y + length, b1)]);
        }
    }
    found.sort_unstable();
    found
}

/// The longest stretch both share. The earliest one when several are as long.
fn longest<T: Eq + Hash>(
    a: &[T],
    places: &HashMap<&T, Vec<usize>>,
    (a0, a1): (usize, usize),
    (b0, b1): (usize, usize),
) -> (usize, usize, usize) {
    let mut best = (a0, b0, 0);
    // for every place in b, how long a stretch ends there
    let mut lengths: HashMap<usize, usize> = HashMap::new();
    for (i, item) in a.iter().enumerate().take(a1).skip(a0) {
        let mut now = HashMap::new();
        for &j in places.get(item).into_iter().flatten().filter(|j| (b0..b1).contains(*j)) {
            let length = 1 + j.checked_sub(1).and_then(|before| lengths.get(&before)).copied().unwrap_or(0);
            now.insert(j, length);
            if length > best.2 {
                best = (i + 1 - length, j + 1 - length, length);
            }
        }
        lengths = now;
    }
    best
}

/// How alike two texts are, from 0 to 1.
pub(crate) fn likeness(a: &str, b: &str) -> f64 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let common: usize = shared(&a, &b).iter().map(|(_, _, length)| length).sum();
    if a.is_empty() && b.is_empty() { 1.0 } else { 2.0 * common as f64 / (a.len() + b.len()) as f64 }
}

/// When each of `wording` is said, from the times of the `heard` words that are the same. Words in between share the
/// time that is left.
pub(crate) fn times(wording: &[String], heard: &[(String, f64)], (start, end): (f64, f64)) -> Vec<f64> {
    let names: Vec<String> = heard.iter().map(|(word, _)| word.clone()).collect();
    let mut known = vec![(-1.0, start)];
    for (a, b, length) in shared(wording, &names) {
        known.extend((0..length).map(|i| ((a + i) as f64, heard[b + i].1)));
    }
    known.push((wording.len() as f64, end));
    let between = |i: usize| {
        let place = i as f64;
        let after = known.iter().position(|(at, _)| *at > place).unwrap_or(known.len() - 1);
        let ((x0, y0), (x1, y1)) = (known[after - 1], known[after]);
        (y1 - y0) / (x1 - x0) * (place - x0) + y0
    };
    (0..wording.len()).map(between).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_stretch_comes_first() {
        let find = |a: &str, b: &str| shared(a.as_bytes(), b.as_bytes());
        assert_eq!(find("abxcd", "abcd"), [(0, 0, 2), (3, 2, 2)]);
        assert_eq!(find(" abcd", "abcd abcd"), [(0, 4, 5)]);
        assert_eq!(find("", "a"), []);
        assert!((likeness("abcd", "bcde") - 0.75).abs() < 1e-9);
    }
}
