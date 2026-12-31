//! Small numeric helpers.

/// Average, or 0 for an empty slice.
pub(crate) fn mean(v: &[f64]) -> f64 {
    if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 }
}

/// Population standard deviation.
pub(crate) fn std_dev(v: &[f64]) -> f64 {
    let m = mean(v);
    mean(&v.iter().map(|x| (x - m).powi(2)).collect::<Vec<_>>()).sqrt()
}

/// Percentile with linear interpolation. `q` goes from 0 to 100. Returns 0 for an empty slice.
pub(crate) fn percentile(v: &[f64], q: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    lerp_at(&s, q / 100.0 * (s.len() - 1) as f64)
}

pub(crate) fn median(v: &[f64]) -> f64 {
    percentile(v, 50.0)
}

/// Index of the first largest value.
pub(crate) fn argmax(v: &[f64]) -> usize {
    v.iter().enumerate().fold(0, |best, (i, x)| if *x > v[best] { i } else { best })
}

/// Value at a fractional index, clamped to both ends.
pub(crate) fn lerp_at(v: &[f64], index: f64) -> f64 {
    let index = index.clamp(0.0, (v.len() - 1) as f64);
    let (low, part) = (index as usize, index.fract());
    v[low] + (v[(low + 1).min(v.len() - 1)] - v[low]) * part
}

/// Least-squares line through the points, as `(slope, intercept)`.
pub(crate) fn fit_line(x: &[f64], y: &[f64]) -> (f64, f64) {
    let (mx, my) = (mean(x), mean(y));
    let var: f64 = x.iter().map(|a| (a - mx).powi(2)).sum();
    let cov: f64 = x.iter().zip(y).map(|(a, b)| (a - mx) * (b - my)).sum();
    let slope = if var > 0.0 { cov / var } else { 0.0 };
    (slope, my - slope * mx)
}

/// `start`, `start + step`, ... below `end`.
pub(crate) fn steps(start: f64, end: f64, step: f64) -> Vec<f64> {
    let count = ((end - start) / step).ceil().max(0.0) as usize;
    (0..count).map(|i| start + i as f64 * step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_interpolates() {
        assert_eq!(percentile(&[4.0, 1.0, 3.0, 2.0], 50.0), 2.5);
        assert_eq!(percentile(&[], 50.0), 0.0);
    }

    #[test]
    fn line_fit_recovers_the_line() {
        let (slope, intercept) = fit_line(&[0.0, 1.0, 2.0], &[1.0, 3.0, 5.0]);
        assert!((slope - 2.0).abs() < 1e-12 && (intercept - 1.0).abs() < 1e-12);
    }

    #[test]
    fn steps_leave_out_the_end() {
        assert_eq!(steps(0.0, 1.0, 0.5), [0.0, 0.5]);
        assert!(steps(1.0, 0.0, 0.5).is_empty());
    }
}
