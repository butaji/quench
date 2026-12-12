//! Lua's arithmetic (`ArithmeticMode::Exact`): the staged rows' integer and float subtypes. An integer is an int32
//! kind (`Val::Int`), as the runtime holds an integer that fits one inline (`Vm::exact_int64`); a float is a binary64
//! kind. The subtype of each result is its row's: two integers' sum, difference or product is an integer, any other
//! operation of Numbers a float.
use super::*;

/// The Lua arithmetic `op` over operands of `kinds`, and the kind it defines; `None` where no row the residual keeps
/// computes it:
/// - two integers whose result the ranges keep in int32 take the int32 row with no overflow test, which is the
///   wrapping int64 result there; where the run has an exact fallback and the ranges do not, the int32 row checks the
///   overflow and restarts the run as the engine's on one (`checked_int32`). Past both an int64 the residual holds
///   no kind for.
/// - a quotient, or an operation with a float operand, takes the binary64 row: its kind is a float's.
pub(in crate::aot::residual) fn exact_arithmetic(
    op: numeric::ArithmeticOperation,
    kinds: (&Val, &Val),
    constants: [Option<f64>; 2],
) -> Option<(NumberOperation, Val)> {
    let integers = integer(kinds.0) && integer(kinds.1);
    if integers && op.operation.integral() {
        let zero = NegativeZero::Ignore;
        let (overflow, kind) =
            match super::rows::arithmetic(op.operation, Domain::Int32, zero, kinds, constants) {
                Some(kind) => (Overflow::Impossible, kind),
                None if checked_int32(op.operation, kinds) => (Overflow::Exit, Val::Int(IntRange::FULL)),
                None => return None,
            };
        let row = numeric::ArithmeticOperation {
            domain: Domain::Int32,
            overflow,
            zero,
            ..op
        };
        return Some((NumberOperation::Arithmetic(row), kind));
    }
    let kind = super::rows::arithmetic(op.operation, Domain::Float64, op.zero, kinds, constants)?;
    Some((NumberOperation::Arithmetic(op), float(kind)))
}

/// Whether a kind is a Lua integer: an int32 kind, not the residue of a wider one (`Val::Wrapped`).
fn integer(kind: &Val) -> bool {
    kind.rank() == Some(RANK_INT32) && !matches!(kind, Val::Wrapped(_))
}

/// The float kind of a binary64 row's result: an int32 kind its range gave names an integral float, which is a
/// Number to the residual, never the integer subtype.
fn float(kind: Val) -> Val {
    match kind.rank() {
        Some(RANK_NUMBER) => kind,
        _ => Val::Number,
    }
}
