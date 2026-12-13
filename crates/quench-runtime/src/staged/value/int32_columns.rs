//! Number columns converted to int32 words outside the staged rows: the interpreter's batch reads.

/// The int32 a safe-integer Number wraps to (its ToInt32), or `None` (`-0` as `0`).
#[inline(always)]
pub fn safe_int32(value: f64) -> Option<i32> {
    crate::vm::operations::safe_integer(value).map(|integer| integer as i32)
}
