//! The comparison of a compiled row's outcome with Concrete's, and the Widen allowance.

use super::*;

/// The outcome of the compiled row `memory` on `left` and `right`, read as `shared::run` reads
/// Concrete's: a relation's predicate is the int32 `0` or `1`.
pub(super) fn run_compiled(
    memory: &CodeMemory,
    operation: NumberOperation,
    left: NumberWord,
    right: NumberWord,
) -> Outcome {
    let relation = matches!(
        operation,
        NumberOperation::Relation(RelationOperation { .. })
    );
    // SAFETY: the function reads its word arguments and writes one word through `result`, a live local.
    let row = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, *mut u64) -> u64>(
            memory.pointer(),
        )
    };
    let mut result = 0_u64;
    match unsafe { row(left.bits(), right.bits(), &mut result) } {
        LEFT => None,
        DEFINED_INT32 if relation => Some(NumberWord::Int(i32::from(result as u32 != 0))),
        DEFINED_INT32 => Some(NumberWord::Int(result as u32 as i32)),
        DEFINED_FLOAT64 => Some(NumberWord::Float(f64::from_bits(result))),
        status => panic!("a compiled row returned status {status}"),
    }
}

/// The index of a pair of operand representations among the four a row may be compiled for.
pub(super) fn kinds_index([left, right]: [Domain; 2]) -> usize {
    usize::from(left == Domain::Float64) * 2 + usize::from(right == Domain::Float64)
}

/// The rows (`shared::Row::label`) where Emit may define, as a binary64, the Number Concrete defines
/// as an int32. A representation split is a real disagreement: downstream facts depend on int32-ness.
/// Under `Overflow::Widen`, `staged/numeric.rs` `int_arithmetic_result` writes the int32 only where
/// `stage.known(widen)` decides it (Concrete); Emit, which cannot, writes the binary64 of every
/// result. The fix belongs in `int_arithmetic_result`: Emit should branch on the overflow flag and
/// write the int32 when it fits, as Concrete does (TOD-2177 finding, owner Engine B). Shrink-only:
/// a listed row that no longer splits fails the test until it is removed here.
pub(super) const WIDEN_ALLOWANCE: [&str; 8] = [
    "Add Int32 overflow Widen zero Exit",
    "Add Int32 overflow Widen zero Ignore",
    "Subtract Int32 overflow Widen zero Exit",
    "Subtract Int32 overflow Widen zero Ignore",
    "Multiply Int32 overflow Widen zero Exit",
    "Multiply Int32 overflow Widen zero Ignore",
    "IncDec decrement false overflow Widen",
    "IncDec decrement true overflow Widen",
];

/// The split `WIDEN_ALLOWANCE` admits: Concrete's int32 and Emit's binary64 of the same Number.
pub(super) fn widen_split(expected: Outcome, actual: Outcome) -> bool {
    matches!((expected, actual), (Some(NumberWord::Int(int)), Some(NumberWord::Float(float)))
        if f64::from(int).to_bits() == float.to_bits())
}

/// The widened rows whose Widen split never showed, each to be removed from the allowance.
pub(super) fn stale_allowances(split_rows: &[bool]) -> Vec<String> {
    WIDEN_ALLOWANCE
        .iter()
        .zip(split_rows)
        .filter(|(_, split)| !**split)
        .map(|(label, _)| format!("remove {label} from the Widen allowance"))
        .collect()
}
