//! Number columns converted to int32 words outside the staged rows: the interpreter's batch reads.

/// The int32 a safe-integer Number wraps to (its ToInt32), or `None` (`-0` as `0`).
#[inline(always)]
pub fn safe_int32(value: f64) -> Option<i32> {
    crate::vm::operations::safe_integer(value).map(|integer| integer as i32)
}

/// Batch-converts safe int32 elements in `values` into `words` (`false` if any is not exact/in range).
#[inline(always)]
pub fn column_safe_int32_words(values: &[f64], words: &mut [i32]) -> bool {
    const MAGIC: f64 = 6755399441055744.0;
    const LIMIT: f64 = 2251799813685248.0;
    let mut exact = true;
    for (out, &value) in words.iter_mut().zip(values) {
        let shifted = value + MAGIC;
        *out = shifted.to_bits() as u32 as i32;
        exact &= (shifted - MAGIC == value) & (value.abs() < LIMIT);
    }
    exact
}
