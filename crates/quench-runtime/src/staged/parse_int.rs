//! `parseInt` of a string's code units in radix 10, a staged row: the one definition the interpreter's fast path (`vm::primitives`)
//! and the b-jit's parse row (`heap_rows`) share. It answers the int32 that `string_extra::parse_integer` answers for
//! text of ASCII whitespace, one optional sign and ASCII digits running to the text's end, when that value fits an int32
//! and is no negative zero. Any other text answers `None`, and the caller runs the full conversion.

#[cfg(not(stencil_build))]
use smallvec::SmallVec;

use super::Stage;
use super::code_units::code_unit;

/// The ASCII digit zero (`0x30`), whose code is subtracted to read a digit's value.
const ASCII_ZERO: u64 = 0x30;

/// The ASCII tab (`0x09`): the first control code unit that whitespace starts at.
const ASCII_TAB: u64 = 0x09;

/// The ASCII controls a whitespace run may hold, from tab through carriage return: five of them.
const ASCII_CONTROL_COUNT: u64 = 5;

/// The ASCII space (`0x20`).
const ASCII_SPACE: u64 = 0x20;

/// The ASCII minus sign (`0x2D`).
const ASCII_MINUS: u64 = 0x2D;

/// The ASCII plus sign (`0x2B`).
const ASCII_PLUS: u64 = 0x2B;

/// The radix of the decimal digits.
pub(crate) const DECIMAL_BASE: u64 = 10;

/// The bit that marks a negative sign in the start word, and its index.
const SIGN_BIT: u64 = 1 << 63;

/// The index of `SIGN_BIT`.
const SIGN_BIT_INDEX: u64 = 63;

/// The bound a value must stay below to fit an int32: 2^31.
const INT32_OVERFLOW_BOUND: u64 = 1 << 31;

/// The int32 `parseInt(text)` (radix 10) answers for the `length` code units at `units` (two
/// bytes a unit where `wide`), as a word holding the int32, and whether the text has that form:
/// ASCII whitespace, one optional sign and ASCII digits running to the end, a value that fits an
/// int32 and is no negative zero. Three scans in turn, each of only its own units: the leading
/// whitespace, the sign, the digits; a text that starts with a digit skips the first two. The one
/// body of the interpreter's fast path and the b-jit's parse row.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn decimal_int32_row<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    length: S::Word,
) -> (S::Cond, S::Word) {
    // Text that starts with a digit (the common case) has no whitespace or sign to scan.
    let some = stage.ne_imm(length, 0u64);
    let leads = starts_with_digit(stage, wide, units, some);
    let marked = marked_start(stage, wide, units, length, some, leads);
    let sign = stage.shr_imm(marked, SIGN_BIT_INDEX);
    let negative = stage.ne_imm(sign, 0u64);
    let start = stage.and_imm(marked, u64::MAX >> 1);
    let value = digits_value(stage, wide, units, start, length);
    int32_verdict(stage, negative, value)
}

/// Whether the text's first unit, where the text is not empty, is an ASCII digit.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn starts_with_digit<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    some: S::Cond,
) -> S::Cond {
    let zero = stage.constant(0);
    let first = stage.choose(
        some,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| code_unit(stage, wide, units, zero),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    );
    let first_digit = stage.add_imm(first, ASCII_ZERO.wrapping_neg());
    let ten = stage.constant(DECIMAL_BASE);
    stage.ult(first_digit, ten)
}

/// The start of the digits, with the sign's top bit set where the sign is minus. Text that starts
/// with a digit has no whitespace or sign: else the first unit past the leading whitespace (or the
/// length), then one optional sign, whose top bit marks it until it is split off.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn marked_start<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    length: S::Word,
    some: S::Cond,
    leads: S::Cond,
) -> S::Word {
    stage.choose(
        leads,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let index = leading_whitespace_end(stage, wide, units, length, some);
            split_sign(stage, wide, units, length, index)
        },
    )
}

/// The index of the first unit past the text's leading ASCII whitespace, or 0 for empty text.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn leading_whitespace_end<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    length: S::Word,
    some: S::Cond,
) -> S::Word {
    stage.choose(
        some,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| {
            let zero = stage.constant(0);
            let [index] = stage.loop_words(
                [zero],
                #[cfg_attr(not(quench_unoptimized), inline(always))]
                |stage, [index]| {
                    let unit = code_unit(stage, wide, units, index);
                    let control = stage.add_imm(unit, ASCII_TAB.wrapping_neg());
                    let five = stage.constant(ASCII_CONTROL_COUNT);
                    let is_control = stage.ult(control, five);
                    let is_space = stage.eq_imm(unit, ASCII_SPACE);
                    let blank = stage.any(is_control, is_space);
                    let next = stage.add_imm(index, 1u64);
                    let more = stage.ult(next, length);
                    (stage.all(blank, more), [stage.select(blank, next, index)])
                },
            );
            index
        },
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    )
}

/// The start past one optional sign at `index`, its top bit set where the sign is minus.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn split_sign<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    length: S::Word,
    index: S::Word,
) -> S::Word {
    let inside = stage.ult(index, length);
    let unit = stage.choose(
        inside,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| code_unit(stage, wide, units, index),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(0),
    );
    let minus = stage.eq_imm(unit, ASCII_MINUS);
    let plus = stage.eq_imm(unit, ASCII_PLUS);
    let signed = stage.any(minus, plus);
    let after = stage.add_imm(index, 1u64);
    let start = stage.select(signed, after, index);
    let marked = stage.or_imm(start, SIGN_BIT);
    stage.select(minus, marked, start)
}

/// The value of the digits from `start` to the end, or all ones where a unit is no digit or the
/// value passes 2^31.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn digits_value<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    start: S::Word,
    length: S::Word,
) -> S::Word {
    let digits = stage.ult(start, length);
    stage.choose(
        digits,
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| digit_run_value(stage, wide, units, start, length),
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage| stage.constant(u64::MAX),
    )
}

/// The value of the digit run from `start` to the end: all ones once a unit is no digit or the value
/// passes 2^31.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn digit_run_value<S: Stage>(
    stage: &mut S,
    wide: bool,
    units: S::Word,
    start: S::Word,
    length: S::Word,
) -> S::Word {
    let zero = stage.constant(0);
    let [_, value] = stage.loop_words(
        [start, zero],
        #[cfg_attr(not(quench_unoptimized), inline(always))]
        |stage, [index, value]| {
            let unit = code_unit(stage, wide, units, index);
            let digit = stage.add_imm(unit, ASCII_ZERO.wrapping_neg());
            let ten = stage.constant(DECIMAL_BASE);
            let is_digit = stage.ult(digit, ten);
            let tens = stage.mul_imm(value, DECIMAL_BASE);
            let grown = stage.add(tens, digit);
            let over = stage.ugt_imm(grown, INT32_OVERFLOW_BOUND);
            let within = stage.not(over);
            let good = stage.all(is_digit, within);
            let next = stage.add_imm(index, 1u64);
            let more = stage.ult(next, length);
            let failed = stage.constant(u64::MAX);
            (
                stage.all(good, more),
                [next, stage.select(good, grown, failed)],
            )
        },
    );
    value
}

/// The int32 of a digit value under its sign: a positive one below 2^31, or a negative one at
/// most 2^31 that is never zero.
#[cfg_attr(not(quench_unoptimized), inline(always))]
fn int32_verdict<S: Stage>(stage: &mut S, negative: S::Cond, value: S::Word) -> (S::Cond, S::Word) {
    let limit = stage.constant(INT32_OVERFLOW_BOUND);
    let below = stage.ult(value, limit);
    let positive = stage.not(negative);
    let positive_ok = stage.all(positive, below);
    let at_most = stage.ugt_imm(value, INT32_OVERFLOW_BOUND);
    let negative_fits = stage.not(at_most);
    let nonzero = stage.ne_imm(value, 0u64);
    let negative_nonzero = stage.all(negative, nonzero);
    let negative_ok = stage.all(negative_nonzero, negative_fits);
    let ok = stage.any(positive_ok, negative_ok);
    let zero = stage.constant(0);
    let negated = stage.sub(zero, value);
    (ok, stage.select(negative, negated, value))
}

/// `decimal_int32_row` on `Concrete` over the units at `units`, `length` of them, as an int32.
#[cfg(not(stencil_build))]
pub(crate) fn decimal_int32_at(wide: bool, units: u64, length: u64) -> Option<i32> {
    let mut stage = super::Concrete::new();
    let (ok, value) = decimal_int32_row(&mut stage, wide, units, length);
    ok.then_some(value as i32)
}

/// The code units a text copies into its inline buffer, which spills to the heap only past them.
#[cfg(not(stencil_build))]
const INLINE_UNITS: usize = 32;

/// The int32 `parseInt(text)` (radix 10) answers for the code units of `text`: the row on
/// `Concrete` over a copy of them, for text not already flat.
#[cfg(not(stencil_build))]
pub(crate) fn decimal_int32(units: impl Iterator<Item = u16>) -> Option<i32> {
    let mut copy: SmallVec<[u16; INLINE_UNITS]> = SmallVec::new();
    copy.extend(units);
    decimal_int32_at(true, copy.as_ptr() as u64, copy.len() as u64)
}

#[cfg(test)]
mod tests;
