//! The kinds of the numeric operators: the Number an arithmetic, remainder or bitwise operation of two kinds is, and
//! the kind it defines (`number`).
use super::*;

/// The staged Number operation a numeric `Binary` is (`staged::numeric::binary_operation`, the one
/// decode every tier takes), with the domain and overflow its operands' kinds decide, and the kind it
/// defines. `truncated`: every use of its value applies ToInt32 (`aot_facts::truncated`). `None` for
/// an operation whose row would leave on these facts (a zero-fill shift by a count that
/// may be zero), which residual images do not keep.
pub(in crate::aot::residual) fn number(
    instruction: WideInstruction,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    kinds.0.rank().zip(kinds.1.rank())?;
    let decoded = decode_number(instruction)?;
    match decoded {
        NumberOperation::Arithmetic(arithmetic) => {
            arithmetic_result(decoded, arithmetic, kinds, constants, truncated)
        }
        // `a % b` of a dividend in `0..` and a divisor in `1..`: an int32 below both, never `-0` nor NaN. Any other
        // pair of Numbers takes the binary64 row, which never leaves.
        NumberOperation::Remainder(numeric::RemainderOperation {
            destination,
            left,
            right,
            ..
        }) => Some(
            integral_remainder(destination, (left, right), kinds, constants)
                .unwrap_or((decoded, Val::Number)),
        ),
        NumberOperation::Bitwise(numeric::BitwiseOperation { operation, .. }) => {
            let kind = match folded_bitwise(operation, kinds, constants) {
                Some(value) => Val::Int(IntRange::singleton(value)),
                None => reals::bitwise_range(operation, kinds, constants)
                    .or_else(|| bitwise(operation, constants))?,
            };
            Some((decoded, kind))
        }
        _ => None,
    }
}

/// The Number operation `instruction` decodes to, the one decode every tier takes.
fn decode_number(instruction: WideInstruction) -> Option<NumberOperation> {
    numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        instruction.operand_b(),
        instruction.operand_c(),
    )
}

/// The Number an arithmetic operation of two kinds is, and the kind it defines (`number`): the unit factor where one
/// holds, else the int32 or wrapping int32 of an integer range that stays exact, else its binary64.
fn arithmetic_result(
    decoded: NumberOperation,
    arithmetic: numeric::ArithmeticOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    let operation = arithmetic.operation;
    if let Some(identity) = reals::unit_factor(
        (operation, arithmetic.destination),
        [arithmetic.left, arithmetic.right],
        [kinds.0, kinds.1],
        constants,
    ) {
        return Some(identity);
    }
    let zero = sign_rule(truncated, constants);
    // Every integer of `IntRange::EXACT` is a binary64, so a truncated operation whose exact result stays
    // within it computes as the wrapping int32 one.
    Some(match integer_range(operation, kinds, constants, range) {
        Some(range) if range.fits_int32() => (
            integral_operation(arithmetic, Domain::Int32, Overflow::Impossible, zero),
            Val::Int(range),
        ),
        Some(range) if truncated && IntRange::EXACT.contains(range) => (
            integral_operation(
                arithmetic,
                Domain::Int32,
                Overflow::Wrap,
                NegativeZero::Ignore,
            ),
            Val::Wrapped(range),
        ),
        _ => (decoded, exact_kind(operation, kinds, constants)),
    })
}

/// The Number an operation of two kinds defines when it is not integral-exact: the integer result of an integer
/// operation, else a quotient's or scaled real's interval, else a Number.
fn exact_kind(
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Val {
    exact_integer(operation, kinds, constants)
        .or_else(|| quotient(operation, (kinds.0, kinds.1), constants))
        .or_else(|| reals::scaled(operation, kinds, constants))
        .unwrap_or(Val::Number)
}

/// The negative-zero rule of an arithmetic result: a product of an int32 and a positive constant is never -0, and a
/// truncated one's sign is never read; any other result may be -0 (`Exit`).
fn sign_rule(truncated: bool, constants: [Option<f64>; 2]) -> NegativeZero {
    if truncated || constants.iter().flatten().all(|constant| *constant > 0.0) {
        NegativeZero::Ignore
    } else {
        NegativeZero::Exit
    }
}

/// `arithmetic` with its domain, overflow and negative-zero rule set (`NumberOperation::Arithmetic`).
fn integral_operation(
    arithmetic: numeric::ArithmeticOperation,
    domain: Domain,
    overflow: Overflow,
    zero: NegativeZero,
) -> NumberOperation {
    NumberOperation::Arithmetic(numeric::ArithmeticOperation {
        domain,
        overflow,
        zero,
        ..arithmetic
    })
}

/// The Number a `/` of an integer range by an integer range of one sign (no 0) is, as the interval it lies in
/// (`Val::Real`), or by a nonzero constant: for a divisor of one sign, `x / y` is monotone in `x` and, at each end of `x`, in `y`, and binary64
/// rounding is monotone too, so the rounded quotients of the four corners bound every quotient. A constant divisor is
/// the range of its one value, and so is a divisor whose kind is one integer (a global the program sets once). `-0`
/// is the quotient of 0 by a negative divisor, and of no other integer (`negative_zero`).
fn quotient(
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
    let (low, high) = corner_hull(corners, negative_zero);
    Some(Val::real(low, high, negative_zero))
}

/// The bounds of a quotient's divisor: its constant, else its kind's range.
fn divisor_bounds(right: &Val, constant: Option<f64>) -> Option<(f64, f64)> {
    match constant {
        Some(divisor) => Some((divisor, divisor)),
        None => right
            .range()
            .map(|divisor| (divisor.min as f64, divisor.max as f64)),
    }
}

/// The least and greatest of a quotient's corners. A corner's 0 is `+0` unless a negative divisor makes `-0` a
/// quotient (`negative_zero`, the corner then `-0` already).
fn corner_hull(corners: [f64; 4], negative_zero: bool) -> (f64, f64) {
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
        .fold(f64::INFINITY, super::kinds::total_min);
    let high = corners
        .iter()
        .map(|corner| zero(*corner))
        .fold(f64::NEG_INFINITY, super::kinds::total_max);
    (low, high)
}

/// `a % b` of a dividend in `0..` and a divisor in `1..`, as the int32 remainder below both.
fn integral_remainder(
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

/// The Number an integer `+`, `-` or `*` of integer operands (int32s or `Integer`s) is, as an `Integer`: binary64
/// rounds it to an integer or overflows to an infinity (`integral::arithmetic`). `None` where it may be NaN.
fn exact_integer(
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
fn integer_operand(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
    match constant {
        Some(_) => range(kind, constant),
        None => kind.integer(),
    }
}

/// The integers an operand may be: its constant where it is a whole one, else its kind's.
pub(super) fn range(kind: &Val, constant: Option<f64>) -> Option<IntRange> {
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
