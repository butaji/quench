//! Integer ranges and quotients of the number operators: the int32 and binary64 kinds an integer or a quotient takes.
use super::*;

/// Whether both operands are held as int32 words, which an int32 row reads (a binary64 constant is not one).
pub(in crate::aot::residual) fn int32_words((left, right): (&Val, &Val)) -> bool {
    left.rank() == Some(super::super::kinds::RANK_INT32)
        && right.rank() == Some(super::super::kinds::RANK_INT32)
}

/// The widest product of int32 operands' range magnitudes (as powers of two) that computes as a checked int32 product:
/// one past it multiplies past int32 on purpose (crypto's 28-bit digit times `1<<24`, or times its 16-bit inverse, a
/// binary64 product exact to 2^53), where a check would restart every run, so it stays a binary64 product. Within it,
/// a product's operands are counters and digits whose products a program keeps in int32 (`2*i`, `xh*h` of 14-bit
/// halves the ranges see as 17 bits).
pub(in crate::aot::residual) const CHECKED_PRODUCT_BITS: u32 = 40;

/// Whether `operation` of two int32s computes as the int32 one with its overflow checked, where the run has an exact
/// fallback to restart from: a sum, a difference, or a product within `CHECKED_PRODUCT_BITS`.
pub(in crate::aot::residual) fn checked_int32(
    run: &crate::aot::residual::heap::Run,
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
) -> bool {
    let bits = |kind: &Val| {
        kind.range().map_or(i32::BITS, |range| {
            u64::BITS
                - range
                    .min
                    .unsigned_abs()
                    .max(range.max.unsigned_abs())
                    .leading_zeros()
        })
    };
    let checked = match operation {
        NumberArithmetic::Add | NumberArithmetic::Subtract => true,
        NumberArithmetic::Multiply => bits(kinds.0) + bits(kinds.1) <= CHECKED_PRODUCT_BITS,
        NumberArithmetic::Divide => false,
    };
    checked && int32_words(kinds) && run.assume()
}

/// The integers an integer `+`, `-` or `*` of two kinds may be (`typed_ir::IntRange`'s own arithmetic), where `operand`
/// reads each operand's integers.
pub(in crate::aot::residual) fn integer_range(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
    operand: fn(&Val, Option<f64>) -> Option<IntRange>,
) -> Option<IntRange> {
    let (a, b) = (operand(left, constants[0])?, operand(right, constants[1])?);
    match operation {
        NumberArithmetic::Add => a.checked_add(b),
        NumberArithmetic::Subtract => a.subtract(b),
        NumberArithmetic::Multiply => a.multiply(b),
        _ => None,
    }
}

/// The integers an operand may be: its constant where it is a whole one, else its kind's.
pub(in crate::aot::residual) fn range(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
    match constant {
        Some(constant) if constant == constant.trunc() && constant.abs() <= f64::from(u32::MAX) => {
            Some(IntRange::singleton(constant as i64))
        }
        Some(_) => None,
        None => kind.range(),
    }
}
