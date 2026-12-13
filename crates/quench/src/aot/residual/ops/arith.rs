//! Number arithmetic, bitwise and integer-range operators: the kinds their results take.
use super::*;

/// The staged Number operation a numeric `Binary` is (`staged::numeric::binary_operation`, the one
/// decode every tier takes), with the domain and overflow its operands' kinds decide, and the kind it
/// defines. `truncated`: every use of its value applies ToInt32 (`aot_facts::truncated`). `None` for
/// an operation whose row would leave on these facts (a zero-fill shift by a count that
/// may be zero), which residual images do not keep.
pub(in crate::aot::residual) fn number(
    run: &crate::aot::residual::heap::Run,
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
        NumberOperation::Arithmetic(op) if op.mode == numeric::ArithmeticMode::Canonical => {
            arithmetic_kind(run, decoded, kinds, constants, truncated)
        }
        // `a % b`: the int32 row where its operands rule out a zero divisor and a `-0` (so neither is tested),
        // else the binary64 row, which never leaves.
        NumberOperation::Remainder(op) if op.mode == numeric::ArithmeticMode::Canonical => {
            Some(remainder_kind(op, kinds, constants))
        }
        NumberOperation::Bitwise(numeric::BitwiseOperation {
            operation,
            mode: numeric::ArithmeticMode::Canonical,
            ..
        }) => Some((decoded, super::rows::bitwise(operation, kinds, constants)?)),
        _ => None,
    }
}

/// `a % b`: the int32 row where its operands rule out a zero divisor and a `-0` (so neither is tested), else the binary64
/// row, which never leaves.
fn remainder_kind(
    op: numeric::RemainderOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> (NumberOperation, Val) {
    match super::rows::remainder(Domain::Int32, kinds, constants) {
        Some(kind) => (
            NumberOperation::Remainder(numeric::RemainderOperation {
                domain: Domain::Int32,
                zero: NegativeZero::Ignore,
                divisor_nonzero: true,
                ..op
            }),
            kind,
        ),
        None => (
            NumberOperation::Remainder(op),
            super::rows::remainder(Domain::Float64, kinds, constants).unwrap_or(Val::Number),
        ),
    }
}

/// The kind of an arithmetic operation: a unit factor's identity, an integer range's int32 or wrapping int32 row, a
/// checked int32 row, or else the binary64 row with the kind its operands' ranges and quotient give it.
fn arithmetic_kind(
    run: &crate::aot::residual::heap::Run,
    decoded: NumberOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> Option<(NumberOperation, Val)> {
    let NumberOperation::Arithmetic(op) = decoded else {
        return None;
    };
    debug_assert_eq!(op.mode, numeric::ArithmeticMode::Canonical);
    if let Some(identity) = reals::unit_factor(
        (op.operation, op.destination),
        [op.left, op.right],
        [kinds.0, kinds.1],
        constants,
    ) {
        return Some(identity);
    }
    Some(arithmetic_row(
        run,
        (decoded, op),
        kinds,
        constants,
        truncated,
    ))
}

/// The kind of an arithmetic row that is no unit factor: the int32 row where its operands rule out every exit, a
/// wrapping int32 row, a checked int32 row, or else the binary64 row (each kind read off its row).
fn arithmetic_row(
    run: &crate::aot::residual::heap::Run,
    (decoded, op): (NumberOperation, numeric::ArithmeticOperation),
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
    truncated: bool,
) -> (NumberOperation, Val) {
    let zero = product_zero(truncated, constants);
    let int32 = op.operation != NumberArithmetic::Divide;
    if let Some(kind) = int32
        .then(|| super::rows::arithmetic(op.operation, Domain::Int32, zero, kinds, constants))
        .flatten()
    {
        return (
            integral_row(op, Domain::Int32, Overflow::Impossible, zero),
            kind,
        );
    }
    // Every integer of `IntRange::EXACT` is a binary64, so a truncated operation whose exact result stays
    // within it computes as the wrapping int32 one.
    match integer_range(op.operation, kinds, constants, range) {
        Some(range) if truncated && IntRange::EXACT.contains(range) && int32_words(kinds) => (
            integral_row(op, Domain::Int32, Overflow::Wrap, NegativeZero::Ignore),
            Val::Wrapped(range),
        ),
        // Two int32s whose result may leave int32, where the run has an exact fallback: the int32 result,
        // checked (an overflow restarts the run as the engine's, `Emitter::trap_block`).
        _ if checked_int32(run, op.operation, kinds) => (
            integral_row(op, Domain::Int32, Overflow::Exit, zero),
            Val::Int(IntRange::FULL),
        ),
        _ => (
            decoded,
            super::rows::arithmetic(op.operation, Domain::Float64, zero, kinds, constants)
                .unwrap_or(Val::Number),
        ),
    }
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
        // `undefined` itself, read by such an operator, is its NaN.
        Val::Optional(..) | Val::NumberOptional(_) | Val::Undefined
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
pub(in crate::aot::residual) fn numeric_pair(
    run: &crate::aot::residual::heap::Run,
    operator: u32,
    left: &Val,
    right: &Val,
) -> (Val, Val) {
    // A relation's `null` is the int32 zero ToNumber reads it as (`null_relation`).
    if null_relation(operator, left, right) {
        let zero = Val::Int(IntRange::singleton(0));
        let convert = |kind: &Val| {
            if *kind == Val::Null { zero } else { *kind }
        };
        return (convert(left), convert(right));
    }
    let present =
        |kind: &Val, other: &Val| checked_present(run, operator, kind, other).unwrap_or(*kind);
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

/// Whether `+` with `other` adds `kind` as a Number: `kind` may be absent (or is `undefined`) and `other` is a Number,
/// not a string (whose StringToNumber `numeric` reads for the other operators).
fn adds_to_number(operator: u32, kind: &Val, other: &Val) -> bool {
    operator == B::Addition as u32
        && (kind.may_be_absent() || *kind == Val::Undefined)
        && !matches!(other, Val::Date)
        && !other.string()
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
    run: &crate::aot::residual::heap::Run,
    state: &[Val],
    instruction: WideInstruction,
) -> Result<Val, String> {
    let kind = register(state, instruction.register_b())?;
    Ok(
        match (
            checked_present(run, B::Addition as u32, &kind, &STEP).unwrap_or(kind),
            instruction.boolean_flag(),
        ) {
            (kind @ (Val::Int(_) | Val::Below(..) | Val::Length(_)), Some(decrement)) => {
                match stepped(&kind, decrement, Domain::Int32) {
                    Some(kind) => kind,
                    None if run.assume() => Val::Int(IntRange::FULL),
                    None => stepped(&kind, decrement, Domain::Float64).unwrap_or(Val::Number),
                }
            }
            (kind @ Val::Integer(_), Some(decrement)) => {
                stepped(&kind, decrement, Domain::Float64).unwrap_or(Val::Number)
            }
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

/// The kind `++` (or, `decrement`, `--`) of a number of `kind` defines in `domain`: its sum row's
/// with the one it steps by (`None` where an int32 step may leave int32).
fn stepped(kind: &Val, decrement: bool, domain: Domain) -> Option<Val> {
    let operation = match decrement {
        true => NumberArithmetic::Subtract,
        false => NumberArithmetic::Add,
    };
    let one = [None, Some(1.0)];
    super::rows::arithmetic(operation, domain, NegativeZero::Ignore, (kind, &STEP), one)
}

/// Whether `++` (or, `decrement`, `--`) of an int32 of `kind` may step past int32, which an int32 result checks.
pub(in crate::aot::residual) fn update_overflows(kind: &Val, decrement: bool) -> bool {
    matches!(kind, Val::Int(_) | Val::Below(..) | Val::Length(_))
        && stepped(kind, decrement, Domain::Int32).is_none()
}
