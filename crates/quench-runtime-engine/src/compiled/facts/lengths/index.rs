use super::*;

/// What proves the index of an element access within its array.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum IndexProof {
    /// Non-negative and below the array's length where it is accessed.
    Proven,
    /// Non-negative and below `bound`, a register of the access's loop whose value the loop's entry
    /// may compare with the length of the array held in `array` once, instead of every access.
    Versioned { array: Register, bound: Register },
    /// Non-negative and at most `max` wherever it is accessed (a mask, a range of the index), so the
    /// loop's entry may compare `max` with the length of the array held in `array` once.
    Ranged { array: Register, max: i64 },
    /// Tested at the access.
    Check,
}

/// The highest index a range proof versions: a loop whose array is shorter than its ceiling fails
/// the entry's comparison and runs interpreted, so a wider ceiling repays no guard.
pub(super) const RANGED_CEILING: i64 = 1 << 16;

/// The array and the index register of an element access, where the instruction is one.
// HAND-WRITTEN [Operation ElementRead; Operation ElementWrite]
// Why: matches ElementRead and ElementWrite to pull out their array and index registers, instead of asking the row for its operands.
// Delete by: a register query on the staged row (staged/element_rows.rs) returns base and key, and this match is removed.
pub(super) fn indexed_access(instruction: WideInstruction) -> Option<(Register, Register)> {
    let (array, index) = match Operation::<u64, ()>::of(instruction) {
        Some(Operation::ElementRead { base, key, .. }) => (Some(base), key.register_index()),
        Some(Operation::ElementWrite { base, key, .. }) => (Some(base), Some(key)),
        _ => return None,
    };
    array.zip(index)
}
