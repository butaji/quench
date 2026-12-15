//! The correctly rounded square root of fdlibm's `__ieee754_sqrt`, bit by bit over the two words.

use super::*;

/// The first root bit, `2^21`, in the high word of the restoring loop.
const ROOT_TOP_BIT: u32 = 0x0020_0000;
/// The bits that a subnormal normalization moves from the low word into the high word.
const LOW_WORD_TO_HIGH_SHIFT: u32 = 11;
/// The left shift that pairs with `LOW_WORD_TO_HIGH_SHIFT`: the bits that stay in the low word.
const LOW_WORD_LEFT_SHIFT: u32 = u32::BITS - LOW_WORD_TO_HIGH_SHIFT;
/// The step that carries an inexact root's low word up by one unit of its last place.
const ROUND_UP_STEP: u32 = 2;

/// The restoring-method state: the root bits `q`/`q1`, the running square `[s0, s1]` and the
/// remainder `[ix0, ix1]`, the last two as 64-bit values split into words.
#[derive(Clone, Copy)]
struct Restoring {
    q: u32,
    q1: u32,
    s0: u32,
    s1: u32,
    ix0: u32,
    ix1: u32,
}

impl Restoring {
    /// Doubles the remainder `[ix0, ix1]`, bringing in the next pair of bits.
    fn shift(&mut self) {
        self.ix0 = self
            .ix0
            .wrapping_add(self.ix0)
            .wrapping_add((self.ix1 & WORD_SIGN) >> (u32::BITS - 1));
        self.ix1 = self.ix1.wrapping_add(self.ix1);
    }

    /// One high root bit `r`: it is set when its square fits in the remainder.
    fn high_bit(&mut self, r: u32) {
        let t = self.s0 + r;
        if t <= self.ix0 {
            self.s0 = t + r;
            self.ix0 -= t;
            self.q += r;
        }
        self.shift();
    }

    /// One low root bit `r`, which may carry into the running square's high word.
    fn low_bit(&mut self, r: u32) {
        let t1 = self.s1.wrapping_add(r);
        let t = self.s0;
        if t < self.ix0 || (t == self.ix0 && t1 <= self.ix1) {
            self.s1 = t1.wrapping_add(r);
            if (t1 & WORD_SIGN) == WORD_SIGN && (self.s1 & WORD_SIGN) == 0 {
                self.s0 += 1;
            }
            self.ix0 = self.ix0.wrapping_sub(t);
            if self.ix1 < t1 {
                self.ix0 = self.ix0.wrapping_sub(1);
            }
            self.ix1 = self.ix1.wrapping_sub(t1);
            self.q1 = self.q1.wrapping_add(r);
        }
        self.shift();
    }
}

/// The square root of a non-negative `x`, computed bit by bit as fdlibm's `__ieee754_sqrt`.
/// Its result is correctly rounded, like the hardware instruction. `+0` and `-0` give themselves,
/// `+Infinity` gives itself, and negative inputs give NaN.
pub(super) fn root(x: f64) -> f64 {
    let ix0 = high_word(x);
    let ix1 = low_word(x);

    // Infinity and NaN: sqrt(+inf) = +inf, and NaN stays NaN.
    if (ix0 & INF_HIGH as u32) == INF_HIGH as u32 {
        return x * x + x;
    }
    // Zero and negative numbers.
    if (ix0 as i32) <= 0 {
        if ((ix0 & !WORD_SIGN) | ix1) == 0 {
            return x;
        } else if (ix0 as i32) < 0 {
            // `x - x` is written as calls: clippy reads the operator form as a mistake, but fdlibm's
            // invalid operation is the NaN of these two differences divided.
            let invalid = core::ops::Sub::sub(x, x);
            return core::ops::Div::div(invalid, invalid);
        }
    }

    let (ix0, ix1, m) = normalize_root(ix0, ix1);
    let (q, q1, inexact) = root_bits(ix0, ix1);
    let (q, q1) = if inexact { round_root(q, q1) } else { (q, q1) };
    root_from_bits(q, q1, m)
}

/// The significand words of a positive finite `x` and its half exponent `m`, with the implicit
/// leading one set and the exponent made even.
fn normalize_root(mut ix0: u32, mut ix1: u32) -> (u32, u32, i32) {
    let mut m = (ix0 >> HIGH_EXP_SHIFT) as i32;
    if m == 0 {
        (ix0, ix1, m) = normalize_subnormal(ix0, ix1, m);
    }
    m -= EXP_BIAS;
    ix0 = (ix0 & HIGH_MANTISSA_MASK as u32) | HIDDEN_BIT as u32;
    if (m & 1) != 0 {
        ix0 = ix0
            .wrapping_add(ix0)
            .wrapping_add((ix1 & WORD_SIGN) >> (u32::BITS - 1));
        ix1 = ix1.wrapping_add(ix1);
    }
    (ix0, ix1, m >> 1)
}

/// Shifts a subnormal significand up until its high word is nonzero; `m` falls by each shift.
fn normalize_subnormal(mut ix0: u32, mut ix1: u32, mut m: i32) -> (u32, u32, i32) {
    while ix0 == 0 {
        m -= LOW_WORD_LEFT_SHIFT as i32;
        ix0 |= ix1 >> LOW_WORD_TO_HIGH_SHIFT;
        ix1 <<= LOW_WORD_LEFT_SHIFT;
    }
    let mut i: u32 = 0;
    while (ix0 & HIDDEN_BIT as u32) == 0 {
        ix0 <<= 1;
        i += 1;
    }
    m -= i as i32 - 1;
    ix0 |= ix1 >> (u32::BITS - i);
    ix1 <<= i;
    (ix0, ix1, m)
}

/// The root bits of the normalized significand `[ix0, ix1]`, and whether the remainder is nonzero.
fn root_bits(ix0: u32, ix1: u32) -> (u32, u32, bool) {
    let mut state = Restoring {
        q: 0,
        q1: 0,
        s0: 0,
        s1: 0,
        ix0,
        ix1,
    };
    state.shift();
    let mut r = ROOT_TOP_BIT;
    while r != 0 {
        state.high_bit(r);
        r >>= 1;
    }
    r = WORD_SIGN;
    while r != 0 {
        state.low_bit(r);
        r >>= 1;
    }
    (state.q, state.q1, (state.ix0 | state.ix1) != 0)
}

/// `q1` rounded by one unit of its last place in the direction that `1 +- 1e-300` picks, with the
/// carry into `q` when `q1` wraps.
fn round_root(mut q: u32, mut q1: u32) -> (u32, u32) {
    let one = 1.0_f64;
    let mut z = one - TINY;
    if z >= one {
        z = one + TINY;
        if q1 == u32::MAX {
            q1 = 0;
            q += 1;
        } else if z > one {
            if q1 == u32::MAX - 1 {
                q += 1;
            }
            q1 = q1.wrapping_add(ROUND_UP_STEP);
        } else {
            q1 = q1.wrapping_add(q1 & 1);
        }
    }
    (q, q1)
}

/// The binary64 root from its root bits `q`/`q1` and half exponent `m`.
fn root_from_bits(q: u32, q1: u32, m: i32) -> f64 {
    let mut hi = (q >> 1).wrapping_add(HALF_HIGH as u32);
    let mut lo = q1 >> 1;
    if (q & 1) == 1 {
        lo |= WORD_SIGN;
    }
    hi = hi.wrapping_add((m << HIGH_EXP_SHIFT) as u32);
    f64::from_bits((u64::from(hi) << u32::BITS) | u64::from(lo))
}
