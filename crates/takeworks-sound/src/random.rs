//! Random numbers in the order NumPy's `default_rng` gives them.
//!
//! The music of a video depends on them. With the same numbers, mixing an old video again gives the
//! sound its user already knows. The generator is PCG64 (O'Neill) and normal numbers use the
//! ziggurat method (Marsaglia and Tsang).

use std::sync::LazyLock;

/// Where the curve of the ziggurat ends and its tail begins, and the area of one layer.
const TAIL: f64 = 3.654_152_885_361_009;
const AREA: f64 = 0.004_928_673_233_974_655;
const LAYERS: usize = 256;
/// Normal numbers are made from this many random bits.
const NORMAL_BITS: u32 = 52;

struct Ziggurat {
    /// Below this, a number lies inside its layer for sure.
    inside: [u64; LAYERS],
    /// Width of one step in each layer.
    width: [f64; LAYERS],
    /// Height of the curve at each layer.
    height: [f64; LAYERS],
}

static ZIGGURAT: LazyLock<Ziggurat> = LazyLock::new(|| {
    let curve = |x: f64| (-0.5 * x * x).exp();
    let steps = 2_f64.powi(NORMAL_BITS as i32);
    let mut table = Ziggurat { inside: [0; LAYERS], width: [0.0; LAYERS], height: [1.0; LAYERS] };
    let base = AREA / curve(TAIL);
    table.inside[0] = (TAIL / base * steps) as u64;
    table.width[0] = base / steps;
    table.width[LAYERS - 1] = TAIL / steps;
    table.height[LAYERS - 1] = curve(TAIL);
    let mut edge = TAIL;
    for layer in (1..LAYERS - 1).rev() {
        let inner = (-2.0 * (AREA / edge + curve(edge)).ln()).sqrt();
        table.inside[layer + 1] = (inner / edge * steps) as u64;
        table.width[layer] = inner / steps;
        table.height[layer] = curve(inner);
        edge = inner;
    }
    table
});

/// A generator that gives the same numbers for the same seed.
#[derive(Debug, Clone)]
pub(crate) struct Random {
    state: u128,
    increment: u128,
    /// Whole numbers take 32 bits at a time. This is the half that is still to be used.
    half: Option<u32>,
}

impl Random {
    pub fn new(seed: u64) -> Self {
        let words = spread(seed);
        let pair = |high: usize| u128::from(words[high]) << 64 | u128::from(words[high + 1]);
        let mut random = Self { state: 0, increment: pair(2) << 1 | 1, half: None };
        random.advance();
        random.state = random.state.wrapping_add(pair(0));
        random.advance();
        random
    }

    fn advance(&mut self) {
        const MULTIPLIER: u128 = 2_549_297_995_355_413_924 << 64 | 4_865_540_595_714_422_341;
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
    }

    fn bits(&mut self) -> u64 {
        self.advance();
        ((self.state >> 64) as u64 ^ self.state as u64).rotate_right((self.state >> 122) as u32)
    }

    /// From 0 up to 1.
    fn fraction(&mut self) -> f64 {
        (self.bits() >> 11) as f64 / 2_f64.powi(53)
    }

    /// From 0 up to `end`.
    pub fn below(&mut self, end: f64) -> f64 {
        end * self.fraction()
    }

    pub fn between(&mut self, from: f64, to: f64) -> f64 {
        from + self.below(to - from)
    }

    fn half_bits(&mut self) -> u32 {
        self.half.take().unwrap_or_else(|| {
            let bits = self.bits();
            self.half = Some((bits >> 32) as u32);
            bits as u32
        })
    }

    /// A whole number from `from` up to `end`, without `end` itself (Lemire's method).
    pub fn integer(&mut self, from: u32, end: u32) -> u32 {
        let count = end.saturating_sub(from);
        if count <= 1 {
            return from;
        }
        let unfair = count.wrapping_neg() % count;
        loop {
            let product = u64::from(self.half_bits()) * u64::from(count);
            if product as u32 >= unfair {
                return from + (product >> 32) as u32;
            }
        }
    }

    /// `count` different numbers below `end`, sorted (Floyd's method).
    pub fn choose(&mut self, end: usize, count: usize) -> Vec<usize> {
        let count = count.min(end);
        let mut chosen = Vec::with_capacity(count);
        for last in end - count..end {
            let number = self.integer(0, last as u32 + 1) as usize;
            chosen.push(if chosen.contains(&number) { last } else { number });
        }
        // NumPy also shuffles them. The order is not needed, but the numbers it takes are.
        for i in (1..count).rev() {
            self.integer(0, i as u32 + 1);
        }
        chosen.sort_unstable();
        chosen
    }

    /// Around 0, spread by 1.
    pub fn normal(&mut self) -> f64 {
        let table = &*ZIGGURAT;
        loop {
            let bits = self.bits();
            let layer = (bits & 0xff) as usize;
            let is_negative = bits >> 8 & 1 == 1;
            let steps = bits >> 9 & ((1 << NORMAL_BITS) - 1);
            let distance = steps as f64 * table.width[layer];
            let signed = if is_negative { -distance } else { distance };
            if steps < table.inside[layer] {
                return signed;
            }
            if layer == 0 {
                loop {
                    let beyond = -(-self.fraction()).ln_1p() / TAIL;
                    let height = -(-self.fraction()).ln_1p();
                    if height + height > beyond * beyond {
                        let is_negative = steps >> 8 & 1 == 1;
                        return if is_negative { -(TAIL + beyond) } else { TAIL + beyond };
                    }
                }
            }
            let (above, below) = (table.height[layer - 1], table.height[layer]);
            if (above - below) * self.fraction() + below < (-0.5 * distance * distance).exp() {
                return signed;
            }
        }
    }

    /// Several normal numbers.
    pub fn normals(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.normal()).collect()
    }

    /// Normal numbers for both sides of a sound.
    pub fn normal_pairs(&mut self, count: usize) -> Vec<[f64; 2]> {
        (0..count).map(|_| [self.normal(), self.normal()]).collect()
    }
}

/// Turns a seed into 256 well mixed bits, as NumPy's `SeedSequence` does.
fn spread(seed: u64) -> [u64; 4] {
    const POOL: usize = 4;
    let scramble = |value: u32, key: &mut u32, step: u32| {
        let value = value ^ *key;
        *key = key.wrapping_mul(step);
        let value = value.wrapping_mul(*key);
        value ^ value >> 16
    };
    let mut key = 0x43b0_d7e5;
    let mut pool = [seed as u32, (seed >> 32) as u32, 0, 0].map(|word| scramble(word, &mut key, 0x931e_8875));
    for from in 0..POOL {
        for to in (0..POOL).filter(|to| *to != from) {
            let other = scramble(pool[from], &mut key, 0x931e_8875);
            let mixed = pool[to].wrapping_mul(0xca01_f9dd_u32).wrapping_sub(other.wrapping_mul(0x4973_f715));
            pool[to] = mixed ^ mixed >> 16;
        }
    }
    let mut key = 0x8b51_f9dd;
    let words: [u32; 2 * POOL] = std::array::from_fn(|i| scramble(pool[i % POOL], &mut key, 0x58f3_8ded));
    std::array::from_fn(|i| u64::from(words[2 * i + 1]) << 32 | u64::from(words[2 * i]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_are_numpys() {
        assert_eq!(spread(0)[0], 0xdb2c_d7e7_b0f4_78be);
        assert_eq!(spread(7)[3], 0xb344_3fad_6038_6cac);
        let mut random = Random::new(5);
        let phases: Vec<u64> = (0..3).map(|_| random.below(6.0).to_bits()).collect();
        assert_eq!(phases, [0x4013_51f0_1e60_1955, 0x4013_63fc_fb78_8b2e, 0x4008_bc52_0be6_8140]);
        let normals = random.normals(2_000_000);
        assert_eq!(normals[..3], [0.420_445_238_065_521_5, 1.136_046_532_489_642_7, 0.109_706_399_321_808_19]);
        // the last one is only right when every layer and the tail took the same number of draws
        assert!((normals[1_999_999] - f64::from_bits(0x3fe3_a409_7260_5a90)).abs() < 1e-14);
    }
}
