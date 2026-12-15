//! Exact binary64 to decimal. For a negative binary exponent -k, multiply
//! the significand by 5^k and move the decimal point left by k places.
//! 2^53 * 5^1074 fits in 768 digits. Positive powers need at most 309.
use super::{SIGNIFICANT, Stage, TEN, div, rem};

const BINARY: u64 = f64::RADIX as u64;
const WIDTH: u32 = 17;
const BASE: u64 = TEN.pow(WIDTH);
const LIMBS: usize = 768usize.div_ceil(WIDTH as usize);
use crate::staged::host_rows::FRACTION;
const HIDDEN: u64 = 1 << FRACTION;
const BIAS: u64 = (f64::MAX_EXP - 1) as u64 + FRACTION as u64;
const CUT: u64 = TEN.pow(WIDTH - SIGNIFICANT);
const HALF: u64 = CUT / BINARY;

#[derive(Clone, Copy)]
pub(super) struct Decimal<W> {
    pub digits: W,
    pub exponent: W,
}

/// A nonzero finite magnitude, with its sign already removed.
pub(super) fn decimal<S: Stage>(s: &mut S, bits: S::Word) -> Decimal<S::Word> {
    let field = s.shr_imm(bits, u64::from(FRACTION));
    let tail = s.and_imm(bits, HIDDEN - 1);
    let normal = s.ne_imm(field, 0u64);
    let full = s.or_imm(tail, HIDDEN);
    let mantissa = s.select(normal, full, tail);
    let one = s.constant(1);
    let field = s.select(normal, field, one);
    let bias = s.constant(BIAS);
    let fractional = s.ult(field, bias);
    let left = s.sub(field, bias);
    let right = s.sub(bias, field);
    let shift = s.select(fractional, right, left);
    let zero = s.constant(0);
    let places = s.select(fractional, right, zero);
    let five = s.constant(TEN / BINARY);
    let two = s.constant(BINARY);
    let factor = s.select(fractional, five, two);
    let mut limbs = [zero; LIMBS + 1];
    limbs[0] = mantissa;
    limbs[LIMBS] = shift;
    let expanded = expand(s, limbs, factor);
    leading(s, &expanded, places)
}

fn expand<S: Stage>(
    s: &mut S,
    words: [S::Word; LIMBS + 1],
    factor: S::Word,
) -> [S::Word; LIMBS + 1] {
    let base = s.constant(BASE);
    let one = s.constant(1);
    s.loop_words(words, |s, mut digits| {
        let count = digits[LIMBS];
        let active = s.ne_imm(count, 0u64);
        let scale = s.select(active, factor, one);
        let mut carry = s.constant(0);
        for limb in &mut digits[..LIMBS] {
            let product = super::mul(s, *limb, scale);
            let sum = s.add(product, carry);
            carry = div(s, sum, base);
            let whole = s.mul_imm(carry, BASE);
            *limb = s.sub(sum, whole);
        }
        digits[LIMBS] = s.sub(count, one);
        (s.ult(one, count), digits)
    })
}

/// Keep the two highest limbs and a sticky bit for the tail below them.
fn leading<S: Stage>(s: &mut S, limbs: &[S::Word], places: S::Word) -> Decimal<S::Word> {
    let zero = s.constant(0);
    let (mut high, mut low) = (zero, zero);
    let (mut sticky, mut power, mut below) = (zero, zero, zero);
    let mut previous = zero;
    for (i, &digit) in limbs[..LIMBS].iter().enumerate() {
        let present = s.ne_imm(digit, 0u64);
        let position = s.constant((i as u64 + 1) * u64::from(WIDTH) - 1);
        power = s.select(present, position, power);
        high = s.select(present, digit, high);
        low = s.select(present, previous, low);
        sticky = s.select(present, below, sticky);
        below = s.or(below, previous);
        previous = digit;
    }
    let exponent = s.sub(power, places);
    let [high, low, exponent] = normalize(s, [high, low, exponent]);
    let tail = s.or(low, sticky);
    rounded(s, high, tail, exponent)
}

fn normalize<S: Stage>(s: &mut S, words: [S::Word; 3]) -> [S::Word; 3] {
    let top = s.constant(BASE / TEN);
    let one = s.constant(1);
    s.loop_words(words, |s, [hi, lo, exp]| {
        let short = s.ult(hi, top);
        let next = div(s, lo, top);
        let shifted = s.mul_imm(hi, TEN);
        let shifted = s.add(shifted, next);
        let high = s.select(short, shifted, hi);
        let rest = rem(s, lo, top);
        let rest = s.mul_imm(rest, TEN);
        let low = s.select(short, rest, lo);
        let smaller = s.sub(exp, one);
        let exp = s.select(short, smaller, exp);
        (s.ult(high, top), [high, low, exp])
    })
}

fn rounded<S: Stage>(s: &mut S, hi: S::Word, tail: S::Word, exponent: S::Word) -> Decimal<S::Word> {
    let cut = s.constant(CUT);
    let digits = div(s, hi, cut);
    let remainder = rem(s, hi, cut);
    let above = s.ugt_imm(remainder, HALF);
    let halfway = s.eq_imm(remainder, HALF);
    let odd = s.and_imm(digits, 1u64);
    let rest = s.or(odd, tail);
    let nonzero = s.ne_imm(rest, 0u64);
    let up = s.all(halfway, nonzero);
    let up = s.any(above, up);
    let next = s.add_imm(digits, 1u64);
    let digits = s.select(up, next, digits);
    let carry = s.eq_imm(digits, TEN.pow(SIGNIFICANT));
    let leading = s.constant(TEN.pow(SIGNIFICANT - 1));
    let next = s.add_imm(exponent, 1u64);
    Decimal {
        digits: s.select(carry, leading, digits),
        exponent: s.select(carry, next, exponent),
    }
}
