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
    checked && int32_words(kinds) && super::super::heap::assume()
}

/// `a % b` of a dividend in `0..` and a divisor in `1..`, as the int32 remainder below both.
pub(in crate::aot::residual) fn integral_remainder(
    destination: Register,
    (left, right): (Operand, Operand),
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let (dividend, divisor) = (range(kinds.0, constants[0])?, range(kinds.1, constants[1])?);
    (dividend.min >= 0 && divisor.min >= 1 && dividend.fits_int32() && divisor.fits_int32())
        .then_some(())?;
    let kind = Val::Int(IntRange::bounds(0, dividend.max.min(divisor.max - 1))?);
    let remainder = NumberOperation::Remainder(numeric::RemainderOperation {
        destination,
        left,
        right,
        domain: Domain::Int32,
        zero: NegativeZero::Ignore,
        divisor_nonzero: true,
    });
    Some((remainder, kind))
}

/// The Number a `/` of an integer range by an integer range of one sign (no 0) is, as the interval it lies in
/// (`Val::Real`), or by a nonzero constant: for a divisor of one sign, `x / y` is monotone in `x` and, at each end of `x`, in `y`, and binary64
/// rounding is monotone too, so the rounded quotients of the four corners bound every quotient. A constant divisor is
/// the range of its one value, and so is a divisor whose kind is one integer (a global the program sets once). `-0`
/// is the quotient of 0 by a negative divisor, and of no other integer (`negative_zero`).
pub(in crate::aot::residual) fn quotient(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    if operation != NumberArithmetic::Divide {
        return None;
    }
    let dividend = range(left, constants[0])?;
    let (low, high) = divisor_bounds(right, constants[1])?;
    if !(low.is_finite() && high.is_finite() && (low > 0.0 || high < 0.0)) {
        return None;
    }
    let corners = [
        dividend.min as f64 / low,
        dividend.min as f64 / high,
        dividend.max as f64 / low,
        dividend.max as f64 / high,
    ];
    let negative_zero = high < 0.0 && dividend.min <= 0 && dividend.max >= 0;
    Some(quotient_bounds(corners, negative_zero))
}

/// The range of a divisor: its constant, or else the bounds of its kind's integers.
pub(in crate::aot::residual) fn divisor_bounds(
    right: &Val,
    constant: Option<f64>,
) -> Option<(f64, f64)> {
    match constant {
        Some(divisor) => Some((divisor, divisor)),
        None => right
            .range()
            .map(|divisor| (divisor.min as f64, divisor.max as f64)),
    }
}

/// The real kind a quotient's corners bound: a corner's 0 is `+0` unless a negative divisor makes `-0` a quotient
/// (`0 / -y`, the corner then `-0` already).
pub(in crate::aot::residual) fn quotient_bounds(corners: [f64; 4], negative_zero: bool) -> Val {
    let zero = |value: f64| {
        if value == 0.0 && !negative_zero {
            0.0
        } else {
            value
        }
    };
    let low = corners
        .iter()
        .map(|corner| zero(*corner))
        .fold(f64::INFINITY, super::super::kinds::total_min);
    let high = corners
        .iter()
        .map(|corner| zero(*corner))
        .fold(f64::NEG_INFINITY, super::super::kinds::total_max);
    Val::real(low, high, negative_zero)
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

/// The Number an integer `+`, `-` or `*` of integer operands (int32s or `Integer`s) is, as an `Integer`: binary64
/// rounds it to an integer or overflows to an infinity (`integral::arithmetic`). `None` where it may be NaN.
pub(in crate::aot::residual) fn exact_integer(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let (a, b) = (
        integer_operand(left, constants[0])?,
        integer_operand(right, constants[1])?,
    );
    integral::arithmetic(operation, a, b).map(Val::Integer)
}

/// The integers an operand may be where an `Integer` counts: its constant where it is a whole one, else its kind's
/// `integer` range.
pub(in crate::aot::residual) fn integer_operand(
    kind: &Val,
    constant: Option<f64>,
) -> Option<IntRange> {
    match constant {
        Some(_) => range(kind, constant),
        None => kind.integer(),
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

/// The value a bitwise operation of two Static int32 operands defines, as the interpreter computes it
/// (`NumberBitwise::fold`, the Concrete stage); `None` unless both are one integer each, or for a zero-fill shift
/// whose result is no int32.
pub(in crate::aot::residual) fn folded_bitwise(
    operation: NumberBitwise,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<i64> {
    let static_int32 = |kind: &Val, constant: Option<f64>| {
        let range = range(kind, constant)?;
        // ToInt32 of an integer is its low 32 bits.
        (range.min == range.max).then_some(range.min as u32 as i32)
    };
    let value = operation.fold(
        static_int32(left, constants[0])?,
        static_int32(right, constants[1])?,
    );
    match operation {
        NumberBitwise::ShiftRightUnsigned => (value >= 0).then_some(i64::from(value)),
        _ => Some(i64::from(value)),
    }
}

/// The kind a bitwise operation defines: an int32 in `0..=k` for a mask by a constant `k` of
/// `0..=i32::MAX` on either side (`x & k`), an int32 of the range `IntRange::shift_right` gives for a signed shift by
/// a constant count (`x >> 14` of any int32 is within 18 bits), else an int32. A zero-fill shift is an int32 (of the
/// range `IntRange::shift_right_unsigned` gives) only by a constant count of 1 to 31, where the row's test of a
/// zero count folds away (`None` otherwise).
pub(in crate::aot::residual) fn bitwise(
    operation: NumberBitwise,
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let whole = |constant: &f64| *constant == constant.trunc();
    Some(match operation {
        NumberBitwise::And => match constants[1].or(constants[0]) {
            Some(mask) if whole(&mask) && (0.0..=f64::from(i32::MAX)).contains(&mask) => {
                Val::Int(IntRange::bounds(0, mask as i64)?)
            }
            _ => INT32,
        },
        NumberBitwise::ShiftRight => match constants[1] {
            Some(count) if whole(&count) => IntRange::FULL
                .shift_right(IntRange::singleton(count as i64))
                .map_or(INT32, Val::Int),
            _ => INT32,
        },
        NumberBitwise::ShiftRightUnsigned => match constants[1] {
            Some(count) if whole(&count) && (1.0..f64::from(u32::BITS)).contains(&count) => {
                Val::Int(IntRange::FULL.shift_right_unsigned(IntRange::singleton(count as i64))?)
            }
            _ => return None,
        },
        _ => INT32,
    })
}
