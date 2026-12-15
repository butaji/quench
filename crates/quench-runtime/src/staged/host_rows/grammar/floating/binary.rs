//! Scale a fixed radix expansion into the binary64 interval. Every
//! binary64 rounding midpoint is a multiple of 2^-1075, hence has at
//! most 1075 fractional decimal digits. Only a sticky bit is needed
//! below that cut, including for a halfway value followed by zeros.
use super::super::integer::{DECIMAL_RADIX, HEX_RADIX};
use super::{SIGN, Span, Stage};
use crate::staged::NumericStage;
use crate::vm::operations::NumberArithmetic;
use crate::wasm::conversion::ScalarConversionOperator as Convert;

const WIDTH: usize = 15;
const WHOLE: usize = 309usize.div_ceil(WIDTH);
const TAIL: usize = 1075usize.div_ceil(WIDTH);
const LIMBS: usize = WHOLE + TAIL;
// Each loop carries the radix limbs and two scalar words.
const SCALARS: usize = 2;
const POINT: u64 = (WIDTH * WHOLE) as u64;
const PLACES: u64 = (WIDTH * TAIL) as u64;
use crate::staged::host_rows::FRACTION;
const GUARD: u64 = 1 << f64::MANTISSA_DIGITS;
const BIAS: u64 = (f64::MANTISSA_DIGITS as i64 + 1 - f64::MIN_EXP as i64) as u64;
const MAX_FIELD: u64 = (f64::MAX_EXP as i64 - f64::MIN_EXP as i64 + 1) as u64;
const INFINITY: u64 = f64::INFINITY.to_bits();

impl<W: Copy> Span<W> {
    pub(super) fn magnitude<S: NumericStage<Word = W>>(&self, s: &mut S) -> W {
        let decimal = s.eq_imm(self.hex, 0u64);
        let wide = s.ugt_imm(self.power, WIDTH as u64);
        let digits = self.digits(s);
        let long = s.ugt_imm(digits, WIDTH as u64);
        let needs_tail = s.any(wide, long);
        let short = s.not(needs_tail);
        let exact = s.all(decimal, short);
        s.choose(exact, |s| self.ratio(s), |s| self.extended(s))
    }

    /// Right-pad to a full decimal limb. Both the numerator and the
    /// power of ten dividing it fit in 53 bits, so only division rounds.
    fn ratio<S: NumericStage<Word = W>>(&self, s: &mut S) -> W {
        let zero = s.constant(0);
        let one = s.constant(1);
        let [_, numerator, denominator] = s.loop_words([zero, zero, one], |s, [i, n, d]| {
            let digit = self.digit(s, i);
            let next = s.mul_imm(n, DECIMAL_RADIX);
            let n = s.add(next, digit);
            let whole = s.ult(i, self.power);
            let scale = s.mul_imm(d, DECIMAL_RADIX);
            let d = s.select(whole, d, scale);
            let next = s.add_imm(i, 1u64);
            let done = s.eq_imm(next, WIDTH as u64);
            (s.not(done), [next, n, d])
        });
        let n = s.convert(Convert::ConvertI64SignedF64, numerator);
        let d = s.convert(Convert::ConvertI64SignedF64, denominator);
        let value = s.float_arithmetic(NumberArithmetic::Divide, n, d);
        s.convert(Convert::ReinterpretF64I64, value)
    }

    fn extended<S: Stage<Word = W>>(&self, s: &mut S) -> W {
        let biased = s.add_imm(self.power, SIGN);
        let huge = s.ugt_imm(biased, SIGN + POINT);
        let minimum = s.constant(SIGN - PLACES);
        let tiny = s.ult(biased, minimum);
        let outside = s.any(huge, tiny);
        s.choose(
            outside,
            |s| {
                let infinity = s.constant(INFINITY);
                let zero = s.constant(0);
                s.select(huge, infinity, zero)
            },
            |s| self.convert(s),
        )
    }

    fn convert<S: Stage<Word = W>>(&self, s: &mut S) -> W {
        let hex = s.ne_imm(self.hex, 0u64);
        let binary = s.constant(HEX_RADIX.pow(WIDTH as u32));
        let decimal = s.constant(DECIMAL_RADIX.pow(WIDTH as u32));
        let base = s.select(hex, binary, decimal);
        let mut words = self.expand(s, hex);
        words[LIMBS] = s.add_imm(self.remainder, BIAS);
        words[LIMBS + 1] = self.sticky(s);
        let normalized = halve(s, words, base);
        let (bits, exponent, tail) = extract(s, normalized, base);
        rounded(s, bits, exponent, tail)
    }

    fn digits<S: Stage<Word = W>>(&self, s: &mut S) -> W {
        let before = s.ult(self.first, self.point);
        let after = s.ult(self.point, self.last);
        let crosses = s.all(before, after);
        let length = s.sub(self.last, self.first);
        let digits = s.add_imm(length, 1u64);
        s.select(crosses, length, digits)
    }

    fn sticky<S: Stage<Word = W>>(&self, s: &mut S) -> W {
        let digits = self.digits(s);
        let available = s.add_imm(self.power, PLACES);
        let lost = s.ult(available, digits);
        let one = s.constant(1);
        let zero = s.constant(0);
        s.select(lost, one, zero)
    }

    fn expand<S: Stage<Word = W>>(&self, s: &mut S, hex: S::Cond) -> [W; LIMBS + SCALARS] {
        let zero = s.constant(0);
        let start = s.add_imm(self.power, POINT.wrapping_neg());
        let end = s.add_imm(self.power, PLACES);
        let mut init = [zero; LIMBS + SCALARS];
        init[LIMBS] = start;
        s.loop_words(init, |s, mut words| {
            let index = words[LIMBS];
            let limit = s.add_imm(index, WIDTH as u64);
            let [_, value] = s.loop_words([index, zero], |s, [at, current]| {
                let digit = self.digit(s, at);
                let decimal = s.mul_imm(current, DECIMAL_RADIX);
                let binary = s.mul_imm(current, HEX_RADIX);
                let scaled = s.select(hex, binary, decimal);
                let sum = s.add(scaled, digit);
                let next = s.add_imm(at, 1u64);
                let done = s.eq(next, limit);
                (s.not(done), [next, sum])
            });
            words.copy_within(1..LIMBS, 0);
            words[LIMBS - 1] = value;
            words[LIMBS] = limit;
            let done = s.eq(limit, end);
            (s.not(done), words)
        })
    }
}

// Divide at least once. The biased exponent remembers the exact
// inverse scale. All integer limbs are zero on exit.
fn halve<S: Stage>(
    s: &mut S,
    words: [S::Word; LIMBS + SCALARS],
    base: S::Word,
) -> [S::Word; LIMBS + SCALARS] {
    let half = s.shr_imm(base, 1u64);
    let zero = s.constant(0);
    s.loop_words(words, |s, mut words| {
        let mut carry = zero;
        for limb in &mut words[..LIMBS] {
            let odd = s.and_imm(*limb, 1u64);
            let high = s.shr_imm(*limb, 1u64);
            *limb = s.add(high, carry);
            let propagate = s.ne_imm(odd, 0u64);
            carry = s.select(propagate, half, zero);
        }
        words[LIMBS] = s.add_imm(words[LIMBS], 1u64);
        words[LIMBS + 1] = s.or(words[LIMBS + 1], carry);
        let integer = words[..WHOLE].iter().fold(zero, |acc, &w| s.or(acc, w));
        (s.ne_imm(integer, 0u64), words)
    })
}

// Extract through the guard bit, stopping earlier for a subnormal.
// The final biased exponent already accounts for the implicit one.
fn extract<S: Stage>(
    s: &mut S,
    words: [S::Word; LIMBS + SCALARS],
    base: S::Word,
) -> (S::Word, S::Word, S::Word) {
    let zero = s.constant(0);
    let one = s.constant(1);
    let mut init = [zero; TAIL + SCALARS];
    init[..TAIL].copy_from_slice(&words[WHOLE..LIMBS]);
    init[TAIL] = words[LIMBS];
    let result = s.loop_words(init, |s, mut data| {
        let mut carry = zero;
        for limb in data[..TAIL].iter_mut().rev() {
            let twice = s.add(*limb, *limb);
            let sum = s.add(twice, carry);
            let small = s.ult(sum, base);
            let reduced = s.sub(sum, base);
            *limb = s.select(small, sum, reduced);
            carry = s.select(small, zero, one);
        }
        let prior = data[TAIL + 1];
        let shifted = s.add(prior, prior);
        let bits = s.or(shifted, carry);
        let exponent = s.sub(data[TAIL], one);
        data[TAIL] = exponent;
        data[TAIL + 1] = bits;
        let more = s.ne_imm(exponent, 0u64);
        let complete = s.ugt_imm(bits, GUARD - 1);
        let incomplete = s.not(complete);
        (s.all(more, incomplete), data)
    });
    let tail = result[..TAIL]
        .iter()
        .fold(words[LIMBS + 1], |acc, &w| s.or(acc, w));
    (result[TAIL + 1], result[TAIL], tail)
}

fn rounded<S: Stage>(s: &mut S, bits: S::Word, exponent: S::Word, tail: S::Word) -> S::Word {
    let fraction = s.shr_imm(bits, 1u64);
    let guard = s.and_imm(bits, 1u64);
    let odd = s.and_imm(fraction, 1u64);
    let remainder = s.or(odd, tail);
    let up = s.ne_imm(remainder, 0u64);
    let zero = s.constant(0);
    let increment = s.select(up, guard, zero);
    let significand = s.add(fraction, increment);
    let field = s.mul_imm(exponent, 1u64 << FRACTION);
    let result = s.add(field, significand);
    let overflow = s.ugt_imm(exponent, MAX_FIELD - 1);
    let infinity = s.constant(INFINITY);
    s.select(overflow, infinity, result)
}
