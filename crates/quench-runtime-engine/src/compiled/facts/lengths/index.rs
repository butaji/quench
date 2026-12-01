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
