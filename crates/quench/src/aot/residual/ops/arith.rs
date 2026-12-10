//! Number arithmetic, bitwise and integer-range operators: the kinds their results take.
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
    let decoded = numeric::binary_operation(
        instruction.binary_operator(),
        instruction.result_register(),
        instruction.operand_b(),
        instruction.operand_c(),
    )?;
    match decoded {
        NumberOperation::Arithmetic(_) => arithmetic_kind(decoded, kinds, constants, truncated),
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
            Some((decoded, bitwise_kind(operation, kinds, constants)?))
        }
        _ => None,
    }
}

/// The kind of a bitwise operation: the int32 its folded operands are, else the range the bitwise operator bounds.
fn bitwise_kind(
    operation: NumberBitwise,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<Val> {
    match folded_bitwise(operation, kinds, constants) {
        Some(value) => Some(Val::Int(IntRange::singleton(value))),
        None => reals::bitwise_range(operation, kinds, constants)
            .or_else(|| bitwise(operation, constants)),
    }
}

/// The kind of an arithmetic operation: a unit factor's identity, an integer range's int32 or wrapping int32 row, a
/// checked int32 row, or else the binary64 row with the kind its operands' ranges and quotient give it.
fn arithmetic_kind(
    decoded: NumberOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    let NumberOperation::Arithmetic(op) = decoded else {
        return None;
    };
    if let Some(identity) = reals::unit_factor(
        (op.operation, op.destination),
        [op.left, op.right],
        [kinds.0, kinds.1],
        constants,
    ) {
        return Some(identity);
    }
    Some(arithmetic_row(decoded, op, kinds, constants, truncated))
}

/// The kind of an arithmetic row that is no unit factor: an integer range's int32 or wrapping int32 row, a checked
/// int32 row, or else the binary64 row.
fn arithmetic_row(
    decoded: NumberOperation,
    op: numeric::ArithmeticOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> (NumberOperation, Val) {
    let zero = product_zero(truncated, constants);
    // Every integer of `IntRange::EXACT` is a binary64, so a truncated operation whose exact result stays
    // within it computes as the wrapping int32 one.
    match integer_range(op.operation, kinds, constants, range) {
        Some(range) if range.fits_int32() => (
            integral_row(op, Domain::Int32, Overflow::Impossible, zero),
            Val::Int(range),
        ),
        Some(range) if truncated && IntRange::EXACT.contains(range) && int32_words(kinds) => (
            integral_row(op, Domain::Int32, Overflow::Wrap, NegativeZero::Ignore),
            Val::Wrapped(range),
        ),
        // Two int32s whose result may leave int32, where the run has an exact fallback: the int32 result,
        // checked (an overflow restarts the run as the engine's, `Emitter::trap_block`).
        _ if checked_int32(op.operation, kinds) => (
            integral_row(op, Domain::Int32, Overflow::Exit, zero),
            Val::Int(IntRange::FULL),
        ),
        _ => (decoded, binary64_kind(op.operation, kinds, constants)),
    }
}

/// The kind of a binary64 row: the exact integer, the quotient, or the scaled real its operands give it.
fn binary64_kind(
    operation: NumberArithmetic,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Val {
    exact_integer(operation, kinds, constants)
        .or_else(|| quotient(operation, (kinds.0, kinds.1), constants))
        .or_else(|| reals::scaled(operation, kinds, constants))
        .unwrap_or(Val::Number)
}
/// The sign of a product's zero: a product of an int32 and a positive constant is never -0; a truncated one's sign is
/// never read.
fn product_zero(truncated: bool, constants: [Option<f64>; 2]) -> NegativeZero {
    if truncated || constants.iter().flatten().all(|constant| *constant > 0.0) {
        NegativeZero::Ignore
    } else {
        NegativeZero::Exit
    }
}

/// The arithmetic operation `op` with its domain, overflow and zero sign decided.
fn integral_row(
    op: numeric::ArithmeticOperation,
    domain: Domain,
    overflow: Overflow,
    zero: NegativeZero,
) -> NumberOperation {
    NumberOperation::Arithmetic(numeric::ArithmeticOperation {
        domain,
        overflow,
        zero,
        ..op
    })
}

/// The kind binary operator `operator` reads an operand of kind `kind` as: a Date's time value, a Number, where the
/// operator converts it with hint number (ToPrimitive calls the Date's `valueOf`): every operator but `+` (whose
/// hint is default: a Date's string) and the equalities (which compare a Date as the object it is).
pub(in crate::aot::residual) fn numeric(operator: u32, kind: &Val) -> Val {
    let by_identity = [
        B::Addition,
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    match kind {
        Val::Date if !by_identity.iter().any(|op| *op as u32 == operator) => Val::Number,
        // A text the build holds, read by an arithmetic operator, is its StringToNumber (`text_number`).
        Val::Text(text) if reads_text_as_number(operator) => {
            text_number(&text.get()).map_or_else(|| *kind, super::super::kinds::number_kind)
        }
        // An int32 or `undefined` (NaN) as an operator that reads `undefined` as NaN reads it (`Val::Optional`); a
        // binary64 Number-or-absent holds `null` apart (`closed_code::NULL_NUMBER`), which the row reads as 0
        // (`absence`).
        Val::Optional(..) | Val::NumberOptional(_)
            if !by_identity.iter().any(|op| *op as u32 == operator) =>
        {
            Val::Number
        }
        kind => *kind,
    }
}

/// Whether binary operator `operator` reads each operand by ToNumber whatever the other is: arithmetic other than `+`.
pub(in crate::aot::residual) fn reads_text_as_number(operator: u32) -> bool {
    [
        B::Subtraction,
        B::Multiplication,
        B::Division,
        B::Remainder,
        B::Exponential,
        B::ShiftLeft,
        B::ShiftRight,
        B::ShiftRightZeroFill,
        B::BitwiseOR,
        B::BitwiseXOR,
        B::BitwiseAnd,
    ]
    .iter()
    .any(|op| *op as u32 == operator)
}

/// StringToNumber of the text `text` the build holds; `None` past ASCII, which the build does not fold.
pub(in crate::aot::residual) fn text_number(text: &str) -> Option<f64> {
    quench_runtime::vm::number::ascii_string_number(text)
}

/// The kinds binary operator `operator` reads its two operands as (`numeric`), where `+` of an int32 or `undefined`
/// (`Val::Optional`) and a Number is a Number too: with no string or object on either side, ToPrimitive leaves both
/// as they are and `+` adds (`undefined` NaN). An equality of an int32-or-absent and a Number is the binary64
/// comparison too: `undefined` and `null` equal no Number, strictly or loosely, as their NaN equals none.
pub(in crate::aot::residual) fn numeric_pair(operator: u32, left: &Val, right: &Val) -> (Val, Val) {
    // A relation's `null` is the int32 zero ToNumber reads it as (`null_relation`).
    if null_relation(operator, left, right) {
        let zero = Val::Int(IntRange::singleton(0));
        let convert = |kind: &Val| {
            if *kind == Val::Null { zero } else { *kind }
        };
        return (convert(left), convert(right));
    }
    let present =
        |kind: &Val, other: &Val| checked_present(operator, kind, other).unwrap_or(*kind);
    let (left, right) = (present(left, right), present(right, left));
    let (left, right) = (numeric(operator, &left), numeric(operator, &right));
    (
        as_number(operator, left, &right),
        as_number(operator, right, &left),
    )
}

/// `kind` as the Number a pair with `other` reads it as: a Number where `+` adds it or an equality compares it.
fn as_number(operator: u32, kind: Val, other: &Val) -> Val {
    if adds_to_number(operator, &kind, other) || equals_number(operator, &kind, other) {
        Val::Number
    } else {
        kind
    }
}

/// Whether `+` with `other` adds `kind` as a Number: `kind` may be absent and `other` is a Number.
fn adds_to_number(operator: u32, kind: &Val, other: &Val) -> bool {
    operator == B::Addition as u32
        && kind.may_be_absent()
        && !matches!(other, Val::Date)
        && numeric(B::Subtraction as u32, other).rank().is_some()
}

/// Whether an equality with `other` compares `kind` as a Number: `kind` may be absent and `other` is a Number or
/// `undefined`.
fn equals_number(operator: u32, kind: &Val, other: &Val) -> bool {
    let equalities = [
        B::StrictEquality,
        B::StrictInequality,
        B::Equality,
        B::Inequality,
    ];
    equalities.iter().any(|op| *op as u32 == operator)
        && kind.may_be_absent()
        && other.numeric_or_undefined()
}

/// Whether `instruction` is arithmetic: a `Binary` of an arithmetic operator or its specialized form (`NumericAdd`,
/// `NumericMultiply`), which `number` types alike.
pub(in crate::aot::residual) fn arithmetic(instruction: WideInstruction) -> bool {
    matches!(
        Operation::<u64, ()>::number_of(instruction),
        Some(NumberOperation::Arithmetic(
            quench_runtime::staged::numeric::ArithmeticOperation { .. }
        ))
    )
}

/// The kind `++` or `--` defines: an int32 where the operand's range keeps the step inside int32's (a
/// branch's bound below another int32, a narrow integer), or where the run has an exact fallback, which checks the
/// step (`Overflow::Exit`, `Emitter::value_plan`); else a Number.
pub(in crate::aot::residual) fn inc_dec(
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let kind = register(state, instruction.register_b())?;
    Ok(
        match (
            checked_present(B::Addition as u32, &kind, &STEP).unwrap_or(kind),
            instruction.boolean_flag(),
        ) {
            (kind @ (Val::Int(_) | Val::Below(..) | Val::Length(_)), Some(decrement)) => {
                let range = kind.range().unwrap_or(IntRange::FULL);
                match int32_step(range, decrement) {
                    Some(stepped) if stepped.fits_int32() => Val::Int(stepped),
                    _ if super::super::heap::assume() => Val::Int(IntRange::FULL),
                    _ => integer_step(range, decrement),
                }
            }
            (Val::Integer(range), Some(decrement)) => integer_step(range, decrement),
            // A Number-or-`undefined` with no `null` steps as its binary64: `undefined`'s NaN steps to NaN, as
            // ToNumeric(undefined) + 1 is.
            (Val::Number | Val::Real(..) | Val::NumberOptional(false), Some(_)) => Val::Number,
            (Val::Unset, _) => Val::Unset,
            (other, _) => return Err(format!("an update of {other:?}")),
        },
    )
}

/// The one an update adds or subtracts: the other operand of the sum it is (`checked_present`).
pub(in crate::aot::residual) const STEP: Val = Val::Int(IntRange { min: 1, max: 1 });

/// The range `++` (or, `decrement`, `--`) of an int32 in `range` steps to, `None` past the integers it holds.
pub(in crate::aot::residual) fn int32_step(range: IntRange, decrement: bool) -> Option<IntRange> {
    let one = IntRange::singleton(1);
    match decrement {
        true => range.subtract(one),
        false => range.checked_add(one),
    }
}

/// Whether `++` (or, `decrement`, `--`) of an int32 of `kind` may step past int32, which an int32 result checks.
pub(in crate::aot::residual) fn update_overflows(kind: &Val, decrement: bool) -> bool {
    matches!(kind, Val::Int(_) | Val::Below(..) | Val::Length(_))
        && !int32_step(kind.range().unwrap_or(IntRange::FULL), decrement)
            .is_some_and(|stepped| stepped.fits_int32())
}

/// An update's integer result past int32, as an `Integer`: a binary64 step of an `Integer` rounds to one
/// (`integral::arithmetic`), so a counter's range settles where rounding stops it instead of leaving the integers.
pub(in crate::aot::residual) fn integer_step(range: IntRange, decrement: bool) -> Val {
    let operation = if decrement {
        NumberArithmetic::Subtract
    } else {
        NumberArithmetic::Add
    };
    integral::arithmetic(operation, range, IntRange::singleton(1)).map_or(Val::Number, Val::Integer)
}
