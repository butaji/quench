//! Number::toString (ECMA-262 6.1.6.1.20) of a finite nonzero Number, core alone, so the VM and a residual image's edge
//! rows (`aot::replay_support`, `aot::residual::host`) run this same file: the shortest digits (step 5) and their
//! layout (steps 6-10). The digits come by free-format
//! printing (Steele & White, Burger & Dybvig): the value and the midpoints to its neighbours are exact fractions
//! r/s, (r - m-)/s and (r + m+)/s of big integers, and digits are generated one at a time until the decimal so far,
//! or the one past it, lies strictly inside the rounding interval (on its edge too where the significand is even,
//! as round-half-even reads it back). Where both do, the nearer is taken, and of two equally near the even one.
//! Each digit costs a multiplication by ten and at most nine subtractions, not a conversion and a read-back.
use super::number_format::{HIDDEN_BIT, LIMB_BITS, SIGN_MASK, SUBNORMAL_EXPONENT, decoded};

/// 32-bit limbs of a `Big`: past 2^1140, the largest scaled numerator (a subnormal's, times 10^324) times ten.
const LIMBS: usize = 40;
/// log10(2) times 2^LOG10_2_SHIFT, rounded down: floor(n log10 2) for any binary64 bit length n.
const LOG10_2_SCALED: i64 = 78_913;
/// The binary point of `LOG10_2_SCALED`.
const LOG10_2_SHIFT: u32 = 18;
/// The base of decimal digits.
const TEN: u32 = 10;
/// The binary exponents whose scaled terms fit in a `u128` (see `shortest_digits`).
const WIDE_FROM: i32 = -120;
/// One past the largest of them.
const WIDE_TO: i32 = 60;
/// The most significant digits a binary64's shortest decimal takes.
const SHORTEST_DIGITS: usize = 17;

/// Unsigned integers wide enough for the scaled terms: one algorithm, run on `u128` where every term fits and on
/// `Big` elsewhere.
trait Wide: Copy {
    fn of(value: u64) -> Self;
    /// Multiplies by 2^bits.
    fn shifted(self, bits: u32) -> Self;
    fn times(&mut self, factor: u32);
    fn plus(&self, other: &Self) -> Self;
    /// Subtracts `other`, which is at most `self`.
    fn minus(&mut self, other: &Self);
    fn compare(&self, other: &Self) -> core::cmp::Ordering;
}

impl Wide for u128 {
    fn of(value: u64) -> Self {
        u128::from(value)
    }
    fn shifted(self, bits: u32) -> Self {
        self << bits
    }
    fn times(&mut self, factor: u32) {
        *self *= u128::from(factor);
    }
    fn plus(&self, other: &Self) -> Self {
        self + other
    }
    fn minus(&mut self, other: &Self) {
        *self -= other;
    }
    fn compare(&self, other: &Self) -> core::cmp::Ordering {
        self.cmp(other)
    }
}

/// An unsigned big integer, least significant limb first.
#[derive(Clone, Copy)]
struct Big {
    limbs: [u32; LIMBS],
}

impl Wide for Big {
    fn of(value: u64) -> Self {
        let mut limbs = [0u32; LIMBS];
        limbs[0] = value as u32;
        limbs[1] = (value >> LIMB_BITS) as u32;
        Big { limbs }
    }

    fn shifted(mut self, bits: u32) -> Self {
        let (words, rest) = ((bits / LIMB_BITS) as usize, bits % LIMB_BITS);
        for at in (0..LIMBS).rev() {
            let limb = |back: usize| {
                at.checked_sub(back)
                    .and_then(|from| self.limbs.get(from))
                    .map_or(0, |l| u64::from(*l))
            };
            let shifted =
                (((limb(words) << LIMB_BITS) | limb(words + 1)) >> (LIMB_BITS - rest)) as u32;
            if let Some(slot) = self.limbs.get_mut(at) {
                *slot = shifted;
            }
        }
        self
    }

    fn times(&mut self, factor: u32) {
        let mut carry = 0u64;
        for limb in self.limbs.iter_mut() {
            let product = u64::from(*limb) * u64::from(factor) + carry;
            *limb = product as u32;
            carry = product >> LIMB_BITS;
        }
    }

    fn plus(&self, other: &Big) -> Big {
        let mut sum = *self;
        let mut carry = 0u64;
        for (limb, add) in sum.limbs.iter_mut().zip(other.limbs) {
            let total = u64::from(*limb) + u64::from(add) + carry;
            *limb = total as u32;
            carry = total >> LIMB_BITS;
        }
        sum
    }

    fn minus(&mut self, other: &Big) {
        let mut borrow = 0i64;
        for (limb, take) in self.limbs.iter_mut().zip(other.limbs) {
            let difference = i64::from(*limb) - i64::from(take) - borrow;
            *limb = difference.rem_euclid(1 << LIMB_BITS) as u32;
            borrow = i64::from(difference < 0);
        }
    }

    fn compare(&self, other: &Big) -> core::cmp::Ordering {
        self.limbs.iter().rev().cmp(other.limbs.iter().rev())
    }
}

/// The value as r/s with the half-gaps m- and m+ to its neighbours, all over one denominator: the even flag says
/// whether the interval's ends read back as the value.
struct Scaled<W> {
    r: W,
    s: W,
    low: W,
    high: W,
    even: bool,
}

/// f * 2^e as r/s with its half-gaps, each doubled so the midpoints are integers; where `narrow`, the lower gap is
/// half the upper one and every term doubles once more.
fn scaled<W: Wide>(significand: u64, exponent: i32, narrow: bool) -> Scaled<W> {
    let narrow = u32::from(narrow);
    let up = exponent.max(0) as u32;
    let down = (-exponent).max(0) as u32;
    let one = W::of(1);
    Scaled {
        r: W::of(significand).shifted(1 + narrow + up),
        s: one.shifted(1 + narrow + down),
        low: one.shifted(up),
        high: one.shifted(narrow + up),
        even: significand & 1 == 0,
    }
}

/// Whether `left` reaches `right`: past it, or on it where the interval's ends count.
fn reaches<W: Wide>(left: &W, right: &W, even: bool) -> bool {
    match left.compare(right) {
        core::cmp::Ordering::Greater => true,
        core::cmp::Ordering::Equal => even,
        core::cmp::Ordering::Less => false,
    }
}

/// Scales `value` by a power of ten so its first digit is the first one generated, and returns that power: the
/// decimal exponent k with 10^(k-1) <= value's upper midpoint < 10^k.
fn normalize<W: Wide>(value: &mut Scaled<W>, bits: i32) -> i32 {
    // value >= 2^(bits-1), so k > floor((bits-1) log10 2); and value < 2^bits.
    let mut k = ((i64::from(bits - 1) * LOG10_2_SCALED) >> LOG10_2_SHIFT) as i32 + 1;
    for _ in 0..k.max(0) {
        value.s.times(TEN);
    }
    for _ in 0..(-k).max(0) {
        value.r.times(TEN);
        value.low.times(TEN);
        value.high.times(TEN);
    }
    // The estimate is at most one too low.
    if reaches(&value.r.plus(&value.high), &value.s, value.even) {
        value.s.times(TEN);
        k += 1;
    }
    k
}

/// The next digit: r times ten divided by s, r keeping the remainder; the half-gaps scale with r.
fn next_digit<W: Wide>(value: &mut Scaled<W>) -> u8 {
    value.r.times(TEN);
    value.low.times(TEN);
    value.high.times(TEN);
    let mut digit = 0u8;
    while value.r.compare(&value.s) != core::cmp::Ordering::Less {
        value.r.minus(&value.s);
        digit += 1;
    }
    digit
}

/// The shortest digits of f * 2^e into `digits`, their count, and the decimal exponent k: the value reads as
/// 0.d1d2... times 10^k. On `u128` where its terms fit: every term stays below ten times 2^(e+56) or 2^(2-e).
fn shortest_digits(magnitude: u64, digits: &mut [u8; SHORTEST_DIGITS]) -> (usize, i32) {
    let (significand, exponent) = decoded(magnitude);
    // The lower neighbour is nearer where the value is a power of two past the smallest normal.
    let narrow = significand == HIDDEN_BIT && exponent > SUBNORMAL_EXPONENT;
    let exponent = exponent as i32;
    let bits = (u64::BITS - significand.leading_zeros()) as i32 + exponent;
    match exponent {
        WIDE_FROM..WIDE_TO => {
            generated(scaled::<u128>(significand, exponent, narrow), bits, digits)
        }
        _ => generated(scaled::<Big>(significand, exponent, narrow), bits, digits),
    }
}

/// The digits of `value`, of bit length `bits`, into `digits`, as `shortest_digits` gives them.
fn generated<W: Wide>(
    mut value: Scaled<W>,
    bits: i32,
    digits: &mut [u8; SHORTEST_DIGITS],
) -> (usize, i32) {
    let k = normalize(&mut value, bits);
    let mut count = 0;
    while count < SHORTEST_DIGITS {
        let digit = next_digit(&mut value);
        let below = reaches(&value.low, &value.r, value.even);
        let above = reaches(&value.r.plus(&value.high), &value.s, value.even);
        let last = match (below, above) {
            (false, false) => None,
            (true, false) => Some(digit),
            (false, true) => Some(digit + 1),
            // Both read back: the nearer, and of two equally near the even one.
            (true, true) => Some(match value.r.shifted(1).compare(&value.s) {
                core::cmp::Ordering::Less => digit,
                core::cmp::Ordering::Greater => digit + 1,
                core::cmp::Ordering::Equal => digit + (digit & 1),
            }),
        };
        if let Some(slot) = digits.get_mut(count) {
            *slot = last.unwrap_or(digit);
        }
        count += 1;
        if last.is_some() {
            break;
        }
    }
    (count, k)
}

/// The most significant digits a binary64's shortest decimal takes (`shortest`).
pub(crate) const DIGITS: usize = SHORTEST_DIGITS;

/// The shortest digits `s` of finite nonzero `value`'s magnitude (ASCII, `count` of them, no leading or trailing
/// zero) and the position `n` of the decimal point before the first of them: the value is 0.s times 10^n.
pub(crate) fn shortest(value: f64) -> ([u8; DIGITS], usize, i32) {
    let mut digits = [0u8; SHORTEST_DIGITS];
    let (count, point) = shortest_digits(value.to_bits() & !SIGN_MASK, &mut digits);
    for digit in &mut digits {
        *digit += b'0';
    }
    (digits, count, point)
}

/// The largest point position written without an exponent (step 7: `n` at most 21).
const PLAIN_POINT_MAX: i32 = 21;
/// The point positions above this one written as `0.` and zeros (step 9: `n` above -6).
const PLAIN_POINT_MIN: i32 = -6;

/// Steps 6-10: the `digits` s and point position n (the value is 0.s times 10^n) laid out as an integer, a
/// fraction, `0.` and zeros, or exponential, each piece passed to `put` in order.
pub(crate) fn lay_out(digits: &[u8], point: i32, put: &mut impl FnMut(&[u8])) {
    let count = digits.len() as i32;
    if count <= point && point <= PLAIN_POINT_MAX {
        put(digits);
        (count..point).for_each(|_| put(b"0"));
    } else if 0 < point && point <= PLAIN_POINT_MAX {
        // Read without a panic path: an image links no formatting (`aot::replay_support`).
        let at = point.max(0).min(count) as usize;
        put(digits.get(..at).unwrap_or_default());
        put(b".");
        put(digits.get(at..).unwrap_or_default());
    } else if PLAIN_POINT_MIN < point && point <= 0 {
        put(b"0.");
        (point..0).for_each(|_| put(b"0"));
        put(digits);
    } else {
        put_exponential(digits, point, put);
    }
}

/// Writes the exponential form `d.ddd e+x` of `digits` whose point position is `point`.
fn put_exponential(digits: &[u8], point: i32, put: &mut impl FnMut(&[u8])) {
    let (first, rest) = (
        digits.get(..1).unwrap_or_default(),
        digits.get(1..).unwrap_or_default(),
    );
    put(first);
    if !rest.is_empty() {
        put(b".");
        put(rest);
    }
    let exponent = point - 1;
    put(if exponent < 0 { b"e-" } else { b"e+" });
    let magnitude = exponent.unsigned_abs();
    let mut divisor = 1;
    while divisor * TEN <= magnitude {
        divisor *= TEN;
    }
    while divisor > 0 {
        put(&[b'0' + (magnitude / divisor % TEN) as u8]);
        divisor /= TEN;
    }
}
