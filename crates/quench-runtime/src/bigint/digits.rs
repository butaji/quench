//! Magnitude arithmetic on little-endian digit slices: schoolbook addition, subtraction,
//! multiplication and Knuth's Algorithm D (TAOCP vol. 2, 4.3.1). Each quotient digit is a
//! three-by-two division by the divisor's top two digits through their reciprocal (Möller
//! and Granlund, "Improved division by invariant integers", 2011, Algorithms 5 and 6), as
//! GMP's `mpn_sbpi1_div_qr` does, so no estimate needs Knuth's correction loop; a one-digit
//! divisor takes two-by-one divisions (Algorithm 4), as V8's `div-schoolbook.cc` does. Every function takes normalized inputs (no zero
//! top digit; zero is the empty slice) unless it says otherwise, and returns the
//! normalized length of what it wrote.

use std::cmp::Ordering;

pub(crate) type Digit = u64;
type Wide = u128;
pub(crate) const DIGIT_BITS: u32 = Digit::BITS;

/// Digits of scratch a call keeps on the stack; longer operands take a heap buffer. Two
/// eight-digit (512-bit) operands' product fits.
pub(crate) const STACK_DIGITS: usize = 16;

/// One digit, as a length in the fixed-size division dispatch.
const ONE_DIGIT: usize = 1;
/// Two digits, as a length in the fixed-size division dispatch.
const PAIR_DIGITS: usize = 2;
/// The digit a left-shifted operand takes beyond its own digits, for the carry out of the shift.
const SHIFT_CARRY_DIGITS: usize = 1;
/// A 256-bit field element's digit count.
const FIELD_DIGITS: usize = 4;
/// Digits of a field element times another: the wider operand of `(a * b) % p`.
const FIELD_PRODUCT_DIGITS: usize = 8;

/// `f` over `len` zeroed digits of scratch.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn with_scratch<R>(len: usize, f: impl FnOnce(&mut [Digit]) -> R) -> R {
    if len <= STACK_DIGITS {
        let mut buffer = [0; STACK_DIGITS];
        f(&mut buffer[..len])
    } else {
        f(&mut vec![0; len])
    }
}

/// The length of `digits` without its zero top digits.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn normalized_len(digits: &[Digit]) -> usize {
    digits
        .iter()
        .rposition(|&digit| digit != 0)
        .map_or(0, |top| top + 1)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn split(wide: Wide) -> (Digit, Digit) {
    (wide as Digit, (wide >> DIGIT_BITS) as Digit)
}

#[cfg_attr(not(quench_unoptimized), inline(always))]
fn join(high: Digit, low: Digit) -> Wide {
    (Wide::from(high) << DIGIT_BITS) | Wide::from(low)
}

pub(crate) fn cmp(a: &[Digit], b: &[Digit]) -> Ordering {
    a.len()
        .cmp(&b.len())
        .then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

/// `a + b` into `out`, `a.len() >= b.len()`, `out.len() > a.len()`.
pub(crate) fn add(a: &[Digit], b: &[Digit], out: &mut [Digit]) -> usize {
    let (out, top) = out[..=a.len()].split_at_mut(a.len());
    let (low, high) = out.split_at_mut(b.len());
    let mut carry = false;
    for ((slot, &x), &y) in low.iter_mut().zip(a).zip(b) {
        (*slot, carry) = x.carrying_add(y, carry);
    }
    for (slot, &x) in high.iter_mut().zip(&a[b.len()..]) {
        (*slot, carry) = x.overflowing_add(Digit::from(carry));
    }
    top[0] = Digit::from(carry);
    a.len() + usize::from(carry)
}

/// `a - b` into `out`, `a >= b`, `out.len() >= a.len()`.
pub(crate) fn sub(a: &[Digit], b: &[Digit], out: &mut [Digit]) -> usize {
    let (low, high) = out[..a.len()].split_at_mut(b.len());
    let mut borrow = false;
    for ((slot, &x), &y) in low.iter_mut().zip(a).zip(b) {
        (*slot, borrow) = x.borrowing_sub(y, borrow);
    }
    for (slot, &x) in high.iter_mut().zip(&a[b.len()..]) {
        (*slot, borrow) = x.overflowing_sub(Digit::from(borrow));
    }
    debug_assert!(!borrow);
    normalized_len(&out[..a.len()])
}

/// `a * b` into `out`, zeroed and `a.len() + b.len()` long. Factors of up to
/// four digits each take a copy of the loops for their lengths, unrolled.
pub(crate) fn mul(a: &[Digit], b: &[Digit], out: &mut [Digit]) -> usize {
    macro_rules! fixed {
        ($(($m:literal, $n:literal)),*) => {
            match (a.len(), b.len()) {
                $(($m, $n) => mul_digits::<$m, $n>(a, b, out),)*
                _ => mul_digits::<0, 0>(a, b, out),
            }
        };
    }
    fixed!(
        (1, 1),
        (1, 2),
        (1, 3),
        (1, 4),
        (2, 1),
        (2, 2),
        (2, 3),
        (2, 4),
        (3, 1),
        (3, 2),
        (3, 3),
        (3, 4),
        (4, 1),
        (4, 2),
        (4, 3),
        (4, 4)
    )
}

/// `mul` of factors of `M` and `N` digits, or of any lengths for 0.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn mul_digits<const M: usize, const N: usize>(
    a: &[Digit],
    b: &[Digit],
    out: &mut [Digit],
) -> usize {
    let (a, b) = (
        &a[..if M == 0 { a.len() } else { M }],
        &b[..if N == 0 { b.len() } else { N }],
    );
    for (shift, &factor) in b.iter().enumerate() {
        let row = &mut out[shift..=shift + a.len()];
        let mut carry: Digit = 0;
        for (slot, &digit) in row.iter_mut().zip(a) {
            let (low, high) = split(
                Wide::from(digit) * Wide::from(factor) + Wide::from(*slot) + Wide::from(carry),
            );
            *slot = low;
            carry = high;
        }
        row[a.len()] = carry;
    }
    normalized_len(&out[..a.len() + b.len()])
}

/// `a << bits` into `out`, zeroed and `a.len() + bits / DIGIT_BITS + 1` long.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn shl(a: &[Digit], bits: usize, out: &mut [Digit]) -> usize {
    let (whole, part) = (bits / DIGIT_BITS as usize, bits as u32 % DIGIT_BITS);
    let out_digits = &mut out[whole..=whole + a.len()];
    if part == 0 {
        out_digits[..a.len()].copy_from_slice(a);
    } else {
        let mut carry = 0;
        for (slot, &digit) in out_digits.iter_mut().zip(a) {
            *slot = (digit << part) | carry;
            carry = digit >> (DIGIT_BITS - part);
        }
        out_digits[a.len()] = carry;
    }
    normalized_len(out)
}

/// `a >> bits` into `out`, at least `a.len() - bits / DIGIT_BITS` long: the length, and
/// whether any one bit shifted out.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn shr(a: &[Digit], bits: usize, out: &mut [Digit]) -> (usize, bool) {
    let (whole, part) = (bits / DIGIT_BITS as usize, bits as u32 % DIGIT_BITS);
    if whole >= a.len() {
        return (0, !a.is_empty());
    }
    let kept = &a[whole..];
    let mut lost = a[..whole].iter().any(|&digit| digit != 0);
    if part == 0 {
        out[..kept.len()].copy_from_slice(kept);
    } else {
        lost |= kept[0] << (DIGIT_BITS - part) != 0;
        for index in 0..kept.len() {
            let next = kept
                .get(index + 1)
                .map_or(0, |&digit| digit << (DIGIT_BITS - part));
            out[index] = (kept[index] >> part) | next;
        }
    }
    (normalized_len(&out[..kept.len()]), lost)
}

/// Division of two-digit numerators by one normalized digit through its reciprocal.
struct Divisor {
    digit: Digit,
    reciprocal: Digit,
}

impl Divisor {
    /// `digit`, whose top bit is set: its reciprocal floor((B² − 1) / d) − B.
    fn new(digit: Digit) -> Self {
        debug_assert!(digit.leading_zeros() == 0);
        let reciprocal = (join(!digit, Digit::MAX) / Wide::from(digit)) as Digit;
        Self { digit, reciprocal }
    }

    /// (`high`:`low`) / d as quotient and remainder, `high < d`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn div(&self, high: Digit, low: Digit) -> (Digit, Digit) {
        let (q0, q1) = split(Wide::from(self.reciprocal) * Wide::from(high) + join(high, low));
        let mut quotient = q1.wrapping_add(1);
        let mut remainder = low.wrapping_sub(quotient.wrapping_mul(self.digit));
        if remainder > q0 {
            quotient = quotient.wrapping_sub(1);
            remainder = remainder.wrapping_add(self.digit);
        }
        if remainder >= self.digit {
            quotient += 1;
            remainder -= self.digit;
        }
        (quotient, remainder)
    }
}

/// Division of three-digit numerators by a normalized two-digit divisor through its
/// reciprocal (Möller and Granlund, Algorithms 5 and 6).
struct DoubleDivisor {
    high: Digit,
    low: Digit,
    reciprocal: Digit,
}

impl DoubleDivisor {
    /// (`high`:`low`), `high`'s top bit set: its reciprocal floor((B³ − 1) / d) − B.
    fn new(high: Digit, low: Digit) -> Self {
        let mut reciprocal = Divisor::new(high).reciprocal;
        let mut p = high.wrapping_mul(reciprocal).wrapping_add(low);
        if p < low {
            reciprocal = reciprocal.wrapping_sub(1);
            if p >= high {
                reciprocal = reciprocal.wrapping_sub(1);
                p = p.wrapping_sub(high);
            }
            p = p.wrapping_sub(high);
        }
        let (t0, t1) = split(Wide::from(reciprocal) * Wide::from(low));
        let (p, overflow) = p.overflowing_add(t1);
        if overflow {
            reciprocal = reciprocal.wrapping_sub(1);
            if join(p, t0) >= join(high, low) {
                reciprocal = reciprocal.wrapping_sub(1);
            }
        }
        Self {
            high,
            low,
            reciprocal,
        }
    }

    /// (`u2`:`u1`:`u0`) / d as the quotient digit and the two-digit remainder,
    /// (`u2`:`u1`) < d.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn div(&self, u2: Digit, u1: Digit, u0: Digit) -> (Digit, Wide) {
        let divisor = join(self.high, self.low);
        let (q0, q1) = split(Wide::from(self.reciprocal) * Wide::from(u2) + join(u2, u1));
        let r1 = u1.wrapping_sub(q1.wrapping_mul(self.high));
        let mut remainder = join(r1, u0)
            .wrapping_sub(Wide::from(self.low) * Wide::from(q1))
            .wrapping_sub(divisor);
        let mut quotient = q1.wrapping_add(1);
        if split(remainder).1 >= q0 {
            quotient = quotient.wrapping_sub(1);
            remainder = remainder.wrapping_add(divisor);
        }
        if remainder >= divisor {
            quotient += 1;
            remainder -= divisor;
        }
        (quotient, remainder)
    }
}

/// `a / b` into `quotient` (zeroed, at least `a.len() - b.len() + 1` long) and `a % b` into
/// `remainder` (at least `b.len()` long), `b` nonzero and `a >= b`: both lengths. The three
/// smallest shapes, a one-digit divisor and two-digit operands, take a copy of the loops for
/// their lengths, which the compiler unrolls; every other shape runs the runtime-sized loops
/// (`div_rem_digits::<0, 0>`), one copy instead of a copy per shape.
pub(crate) fn div_rem(
    a: &[Digit],
    b: &[Digit],
    quotient: &mut [Digit],
    remainder: &mut [Digit],
) -> (usize, usize) {
    macro_rules! fixed {
        ($(($m:ident, $n:ident)),*) => {
            match (a.len(), b.len()) {
                $(($m, $n) => div_rem_digits::<$m, $n>(a, b, quotient, remainder),)*
                _ => div_rem_digits::<0, 0>(a, b, quotient, remainder),
            }
        };
    }
    // A 256-bit field element is four digits, and its product with another eight: the pairs
    // Ed25519's `(a * b) % p` divides, const-sized so the loops unroll and no length tests stay.
    // Their bodies stay out of line, so `div_rem` keeps the size the other arms gave it.
    match (a.len(), b.len()) {
        (FIELD_DIGITS, FIELD_DIGITS) => {
            field_div_rem::<FIELD_DIGITS, FIELD_DIGITS>(a, b, quotient, remainder)
        }
        (FIELD_PRODUCT_DIGITS, FIELD_DIGITS) => {
            field_div_rem::<FIELD_PRODUCT_DIGITS, FIELD_DIGITS>(a, b, quotient, remainder)
        }
        _ => fixed!(
            (ONE_DIGIT, ONE_DIGIT),
            (PAIR_DIGITS, ONE_DIGIT),
            (PAIR_DIGITS, PAIR_DIGITS)
        ),
    }
}

/// `div_rem_digits` out of line, for the length pairs whose specialization would otherwise
/// inline its body into `div_rem` and grow every caller of the dispatch.
#[inline(never)]
fn field_div_rem<const M: usize, const N: usize>(
    a: &[Digit],
    b: &[Digit],
    quotient: &mut [Digit],
    remainder: &mut [Digit],
) -> (usize, usize) {
    div_rem_digits::<M, N>(a, b, quotient, remainder)
}

/// `div_rem` of an `M`-digit dividend by an `N`-digit divisor, or of any lengths for 0.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn div_rem_digits<const M: usize, const N: usize>(
    a: &[Digit],
    b: &[Digit],
    quotient: &mut [Digit],
    remainder: &mut [Digit],
) -> (usize, usize) {
    let (m, n) = (
        if M == 0 { a.len() } else { M },
        if N == 0 { b.len() } else { N },
    );
    let (a, b) = (&a[..m], &b[..n]);
    let shift = b[n - 1].leading_zeros();
    // Each shifted operand takes one more digit, which stays zero for the divisor.
    with_scratch(
        (m + SHIFT_CARRY_DIGITS) + (n + SHIFT_CARRY_DIGITS),
        |scratch| {
            let (u, v) = scratch.split_at_mut(m + SHIFT_CARRY_DIGITS);
            normalize(a, shift, u);
            normalize(b, shift, v);
            let v = &v[..n];
            if n == 1 {
                return divide_by_digit(u, m, shift, v[0], quotient, remainder);
            }
            let divisor = DoubleDivisor::new(v[n - 1], v[n - PAIR_DIGITS]);
            divide_by_divisor(u, v, m, divisor, quotient);
            denormalize(&u[..n], shift, remainder);
            (
                normalized_len(&quotient[..=m - n]),
                normalized_len(&remainder[..n]),
            )
        },
    )
}

/// Divides the normalized `m + 1`-digit dividend `u` by one normalized digit: the quotient
/// goes to `quotient[..m]`, the remainder, unshifted, to `remainder[0]`.
#[inline]
fn divide_by_digit(
    u: &[Digit],
    m: usize,
    shift: u32,
    divisor: Digit,
    quotient: &mut [Digit],
    remainder: &mut [Digit],
) -> (usize, usize) {
    let divisor = Divisor::new(divisor);
    // The shift's carry digit is below the shifted divisor.
    let mut rest = u[m];
    for index in (0..m).rev() {
        (quotient[index], rest) = divisor.div(rest, u[index]);
    }
    remainder[0] = rest >> shift;
    (
        normalized_len(&quotient[..m]),
        usize::from(remainder[0] != 0),
    )
}

/// Algorithm D's quotient loop over the normalized dividend `u` and the `n`-digit normalized
/// divisor `v` (`n >= 2`): the quotient goes to `quotient[..=m - n]`, the remainder stays in
/// the low `n` digits of `u`.
#[inline]
fn divide_by_divisor(
    u: &mut [Digit],
    v: &[Digit],
    m: usize,
    divisor: DoubleDivisor,
    quotient: &mut [Digit],
) {
    let n = v.len();
    // Each step divides the window's top digits, below the divisor times the digit base,
    // and leaves the window's remainder in its low `n` digits, the next window's top.
    for j in (0..=m - n).rev() {
        let window = &mut u[j..=j + n];
        if window[n] == divisor.high && window[n - 1] == divisor.low {
            // The quotient digit is B − 1, which the three-by-two division cannot give.
            sub_mul(&mut window[..n], v, Digit::MAX);
            quotient[j] = Digit::MAX;
            continue;
        }
        let (mut estimate, rest) = divisor.div(window[n], window[n - 1], window[n - PAIR_DIGITS]);
        let borrow = sub_mul(
            &mut window[..n - PAIR_DIGITS],
            &v[..n - PAIR_DIGITS],
            estimate,
        );
        let (rest, borrowed) = rest.overflowing_sub(Wide::from(borrow));
        (window[n - PAIR_DIGITS], window[n - 1]) = split(rest);
        if borrowed {
            // The estimate was one too large: add the divisor back once.
            let carry = add_into(&mut window[..n], v);
            debug_assert!(carry);
            estimate -= 1;
        }
        quotient[j] = estimate;
    }
}

/// `a << shift` into `out[..=a.len()]`, `shift < DIGIT_BITS`: Algorithm D's normalization.
/// Each carry shifts in two steps, so a zero `shift` carries zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn normalize(a: &[Digit], shift: u32, out: &mut [Digit]) {
    let out = &mut out[..=a.len()];
    let mut carry = 0;
    for (slot, &digit) in out.iter_mut().zip(a) {
        *slot = (digit << shift) | carry;
        carry = (digit >> 1) >> (DIGIT_BITS - 1 - shift);
    }
    out[a.len()] = carry;
}

/// `a >> shift` into `out[..a.len()]`, `shift < DIGIT_BITS`: `normalize` undone.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn denormalize(a: &[Digit], shift: u32, out: &mut [Digit]) {
    for (index, slot) in out[..a.len()].iter_mut().enumerate() {
        let next = a
            .get(index + 1)
            .map_or(0, |&digit| (digit << 1) << (DIGIT_BITS - 1 - shift));
        *slot = (a[index] >> shift) | next;
    }
}

/// `u -= v * factor` over `v.len()` digits: the digit borrowed out of the top.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn sub_mul(u: &mut [Digit], v: &[Digit], factor: Digit) -> Digit {
    let mut carry: Digit = 0;
    for (slot, &digit) in u.iter_mut().zip(v) {
        let (low, high) = split(Wide::from(digit) * Wide::from(factor) + Wide::from(carry));
        let (difference, borrowed) = slot.overflowing_sub(low);
        *slot = difference;
        carry = high + Digit::from(borrowed);
    }
    carry
}

/// `u += v` over `v.len()` digits: whether it carried out of the top.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn add_into(u: &mut [Digit], v: &[Digit]) -> bool {
    let mut carry = false;
    for (slot, &digit) in u.iter_mut().zip(v) {
        (*slot, carry) = slot.carrying_add(digit, carry);
    }
    carry
}
