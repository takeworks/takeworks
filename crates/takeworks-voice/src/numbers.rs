//! Small sums over rows of numbers.

/// The sum of the products of two rows, added in sixteen lanes so the processor can do them side by side.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    const LANES: usize = 16;
    let (a, a_rest) = a.as_chunks::<LANES>();
    let (b, b_rest) = b.as_chunks::<LANES>();
    let mut lanes = [0f32; LANES];
    for (a, b) in a.iter().zip(b) {
        for lane in 0..LANES {
            lanes[lane] += a[lane] * b[lane];
        }
    }
    lanes.iter().sum::<f32>() + a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum::<f32>()
}

/// Where the largest number is, the first of equals.
pub fn largest(numbers: impl IntoIterator<Item = f32>) -> usize {
    numbers
        .into_iter()
        .enumerate()
        .fold((0, f32::NEG_INFINITY), |best, (at, n)| if n > best.1 { (at, n) } else { best })
        .0
}

/// Adds a row to another one.
pub fn add(row: &mut [f32], more: &[f32]) {
    row.iter_mut().zip(more).for_each(|(number, more)| *number += more);
}
