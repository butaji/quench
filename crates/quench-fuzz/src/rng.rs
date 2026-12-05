//! SplitMix64: a seeded stream, so a seed names its program on every host.

pub struct Rng(u64);

/// SplitMix64's increment and output mixers (Steele, Lea and Flood, OOPSLA 2014).
const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;
const MIX_A: u64 = 0xBF58_476D_1CE4_E5B9;
const MIX_B: u64 = 0x94D0_49BB_1331_11EB;
/// The right shifts that fold high bits down, one before each multiply and one into the output.
const FIRST_FOLD: u32 = 30;
const SECOND_FOLD: u32 = 27;
const OUTPUT_FOLD: u32 = 31;

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(GAMMA);
        let mut z = self.0;
        z = (z ^ (z >> FIRST_FOLD)).wrapping_mul(MIX_A);
        z = (z ^ (z >> SECOND_FOLD)).wrapping_mul(MIX_B);
        z ^ (z >> OUTPUT_FOLD)
    }

    /// A number in `0..n`; `n` is positive.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    /// Whether an event of odds one in `n` happens; `n` is positive.
    pub fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}
