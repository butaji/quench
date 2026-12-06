//! Integer and Number operators: the staged Number operation a `Binary` is, its kind, and `++`/`--`.
use super::*;
use quench_runtime::staged::numeric::{ArithmeticOperation, BitwiseOperation, RemainderOperation};

/// The staged Number operation a numeric `Binary` is (`staged::numeric::binary_operation`, the one
/// decode every tier takes), with the domain and overflow its operands' kinds decide, and the kind it
/// defines. `truncated`: every use of its value applies ToInt32 (`aot_facts::truncated`). `None` for
/// an operation whose row would leave on these facts (a remainder, a zero-fill shift by a count that
/// may be zero), which residual images do not keep.
pub(crate) fn number(
    instruction: WideInstruction,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    kinds.0.rank().zip(kinds.1.rank())?;
    let decoded = numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        instruction.operand_b(),
        instruction.operand_c(),
    )?;
    match decoded {
        NumberOperation::Arithmetic(ArithmeticOperation { .. }) => {
            arithmetic_number(decoded, kinds, constants, truncated)
        }
        NumberOperation::Remainder(RemainderOperation { .. }) => {
            remainder_number(decoded, kinds, constants)
        }
        NumberOperation::Bitwise(BitwiseOperation { .. }) => {
            bitwise_number(decoded, kinds, constants)
        }
        _ => None,
    }
}

/// The Number of an integer or real `+`, `-` or `*` (the `Arithmetic` row `decoded` is): its int32 form where `int32_kind`
/// gives one, else the kind `arithmetic_kind` gives.
fn arithmetic_number(
    decoded: NumberOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    let NumberOperation::Arithmetic(ArithmeticOperation {
        destination,
        left,
        right,
        operation,
        ..
    }) = decoded
    else {
        return None;
    };
    Some(match int32_kind(operation, kinds, constants, truncated) {
        Some((overflow, zero, kind)) => (
            NumberOperation::Arithmetic(ArithmeticOperation {
                destination,
                left,
                right,
                operation,
                domain: Domain::Int32,
                overflow,
                zero,
            }),
            kind,
        ),
        None => (decoded, arithmetic_kind(operation, kinds, constants)),
    })
}

/// The Number of a `%` (the `Remainder` row `decoded` is): an int32 kind where `remainder_kind` bounds it.
fn remainder_number(
    decoded: NumberOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let NumberOperation::Remainder(RemainderOperation {
        destination,
        left,
        right,
        ..
    }) = decoded
    else {
        return None;
    };
    let (dividend, divisor) = (range(kinds.0, constants[0])?, range(kinds.1, constants[1])?);
    let kind = remainder_kind(dividend, divisor)?;
    Some((
        NumberOperation::Remainder(RemainderOperation {
            destination,
            left,
            right,
            domain: Domain::Int32,
            zero: NegativeZero::Ignore,
            divisor_nonzero: true,
        }),
        kind,
    ))
}

/// The kind of `a % b` of a dividend and a divisor: `a % b` of a dividend in `0..` and a divisor in `1..` is an int32
/// below both, never `-0` nor NaN. `None` for any other operands.
fn remainder_kind(dividend: IntRange, divisor: IntRange) -> Option<Val> {
    (dividend.min >= 0 && divisor.min >= 1 && dividend.fits_int32() && divisor.fits_int32())
        .then_some(())?;
    Some(Val::Int(IntRange::bounds(
        0,
        dividend.max.min(divisor.max - 1),
    )?))
}

/// The Number of a bitwise operation (the `Bitwise` row `decoded` is): the int32 a folded pair of Static operands
/// defines, else the kind `reals::bitwise_range` or `bitwise` gives.
fn bitwise_number(
    decoded: NumberOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let NumberOperation::Bitwise(BitwiseOperation { operation, .. }) = decoded else {
        return None;
    };
    let kind = match folded_bitwise(operation, kinds, constants) {
        Some(value) => Val::Int(IntRange::singleton(value)),
        None => reals::bitwise_range(operation, kinds, constants)
            .or_else(|| bitwise(operation, constants))?,
    };
    Some((decoded, kind))
}

/// The Number a `/` of an int32 range by a nonzero constant is, as the interval it lies in (`Val::Real`): division by a
/// constant is monotone and binary64 rounding is too, so the rounded endpoints bound every quotient. A divisor of
/// nonzero divisor's sign decides whether `-0` is a quotient (`negative_zero`).
fn quotient(
    operation: NumberArithmetic,
    (left, _): (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    if operation != NumberArithmetic::Divide {
        return None;
    }
    let dividend = range(left, constants[0])?;
    let divisor = constants[1].filter(|divisor| divisor.is_finite() && *divisor != 0.0)?;
    let (low, high) = (dividend.min as f64 / divisor, dividend.max as f64 / divisor);
    // `-0` is the quotient of 0 by a negative divisor, and of no other integer; a positive divisor's endpoints are `+0`.
    let negative_zero = divisor < 0.0 && dividend.min <= 0 && dividend.max >= 0;
    let zero = |value: f64| {
        if value == 0.0 && !negative_zero {
            0.0
        } else {
            value
        }
    };
    Some(Val::real(
        kinds::total_min(zero(low), zero(high)),
        kinds::total_max(zero(low), zero(high)),
        negative_zero,
    ))
}

/// The integers an integer `+`, `-` or `*` of two kinds may be (`typed_ir::IntRange`'s own arithmetic), where `operand`
/// reads each operand's integers.
fn integer_range(
    operation: NumberArithmetic,
    (left, right): (&Val, &Val),
    constants: [Option<f64>; 2],
    operand: fn(&Val, Option<f64>) -> Option<IntRange>,
) -> Option<IntRange> {
    let (a, b) = (operand(left, constants[0])?, operand(right, constants[1])?);
    match operation {
        NumberArithmetic::Add => a.add(b),
        NumberArithmetic::Subtract => a.subtract(b),
        NumberArithmetic::Multiply => a.multiply(b),
        _ => None,
    }
}

/// The Number an integer `+`, `-` or `*` of integer operands (int32s or `Integer`s) is, as an `Integer`: `None` unless
/// the exact result stays within `IntRange::EXACT`, where binary64 holds every integer exactly and the operation
/// (`decoded`, binary64) computes it exactly.
fn exact_integer(
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    let range = integer_range(operation, kinds, constants, integer_operand)?;
    IntRange::EXACT
        .contains(range)
        .then_some(Val::Integer(range))
}

/// The integers an operand may be where an `Integer` counts: its constant where it is a whole one, else its kind's
/// `integer` range.
fn integer_operand(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
    match constant {
        Some(_) => range(kind, constant),
        None => kind.integer(),
    }
}

/// The integers an operand may be: its constant where it is a whole one, else its kind's.
fn range(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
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
fn folded_bitwise(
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
/// `0..=i32::MAX` on either side (`x & k`), else an int32. A zero-fill shift is an int32 (of the range
/// `IntRange::shift_right_unsigned` gives) only by a constant count of 1 to 31, where the row's test of a
/// zero count folds away (`None` otherwise).
fn bitwise(operation: NumberBitwise, constants: [Option<f64>; 2]) -> Option<Val> {
    let whole = |constant: &f64| *constant == constant.trunc();
    Some(match operation {
        NumberBitwise::And => match constants[1].or(constants[0]) {
            Some(mask) if whole(&mask) && (0.0..=f64::from(i32::MAX)).contains(&mask) => {
                Val::Int(IntRange::bounds(0, mask as i64)?)
            }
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

/// An update's integer result past int32, as an `Integer`: a binary64 step of an integer within `IntRange::EXACT` rounds
/// to an integer within it (2^53 + 1 is 2^53), so the range is the stepped one clamped there, and a counter's range
/// settles at its end instead of leaving the integers.
fn integer_step(stepped: Option<IntRange>) -> Val {
    stepped
        .and_then(|range| range.intersect(IntRange::EXACT))
        .map_or(Val::Number, Val::Integer)
}

/// The kind `++` or `--` defines: an int32 where the operand's range keeps the step inside int32's (a
/// branch's bound below another int32, a narrow integer), else a Number.
pub(super) fn inc_dec(state: &[Val], instruction: WideInstruction) -> Result<Val, String> {
    let one = IntRange::singleton(1);
    Ok(
        match (
            register(state, instruction.register_b())?,
            instruction.boolean_flag(),
        ) {
            (kind @ (Val::Int(_) | Val::Below(..) | Val::Length(_)), Some(decrement)) => match {
                let range = kind.range().unwrap_or(IntRange::FULL);
                if decrement {
                    range.subtract(one)
                } else {
                    range.add(one)
                }
            } {
                Some(stepped) if stepped.fits_int32() => Val::Int(stepped),
                stepped => integer_step(stepped),
            },
            (Val::Integer(range), Some(decrement)) => integer_step(if decrement {
                range.subtract(one)
            } else {
                range.add(one)
            }),
            (Val::Number | Val::Real(..), Some(_)) => Val::Number,
            (Val::Unset, _) => Val::Unset,
            (other, _) => return Err(format!("an update of {other:?}")),
        },
    )
}

/// The sign of zero an operation's result may carry: a product of an int32 and a positive constant is never -0, and a
/// truncated operation's sign is never read.
fn zero_sign(truncated: bool, constants: [Option<f64>; 2]) -> NegativeZero {
    if truncated || constants.iter().flatten().all(|constant| *constant > 0.0) {
        NegativeZero::Ignore
    } else {
        NegativeZero::Exit
    }
}

/// The kind of an arithmetic operation whose exact result leaves int32: the exact integer, the quotient, the scaled real,
/// else a Number.
fn arithmetic_kind(
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Val {
    exact_integer(operation, kinds, constants)
        .or_else(|| quotient(operation, (kinds.0, kinds.1), constants))
        .or_else(|| reals::scaled(operation, kinds, constants))
        .unwrap_or(Val::Number)
}

/// The int32 form of an arithmetic operation: where its exact result fits int32, its own zero sign (`Overflow::Impossible`);
/// else a truncated one whose exact result stays within `IntRange::EXACT` wraps (every integer of `IntRange::EXACT` is a
/// binary64, so the wrapping int32 operation computes it). `None` for any other operation.
fn int32_kind(
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(Overflow, NegativeZero, Val)> {
    let range = integer_range(operation, kinds, constants, range)?;
    if range.fits_int32() {
        Some((
            Overflow::Impossible,
            zero_sign(truncated, constants),
            Val::Int(range),
        ))
    } else if truncated && IntRange::EXACT.contains(range) {
        Some((Overflow::Wrap, NegativeZero::Ignore, Val::Wrapped(range)))
    } else {
        None
    }
}
