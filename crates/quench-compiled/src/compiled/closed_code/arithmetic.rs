//! The integer arithmetic and word reshaping of a closed function's int64 and int32 values, as Cranelift builder
//! entries of `quench_runtime::staged::closed_numbers`.
use super::*;

use quench_emit::Builder;
use quench_runtime::staged::closed_numbers as staged;

/// The int32 `value` plus one.
pub fn incremented(builder: &mut Builder<'_>, value: ir::Value) -> ir::Value {
    staged::incremented(builder, value)
}

pub fn sign_extended(builder: &mut Builder<'_>, int32: ir::Value) -> ir::Value {
    staged::sign_extended(builder, int32)
}

/// The int64 `value` plus `by`.
pub fn offset(builder: &mut Builder<'_>, value: ir::Value, by: i64) -> ir::Value {
    staged::offset(builder, value, by)
}

/// The int64 `first` less `second`.
pub fn difference(
    builder: &mut Builder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    staged::difference(builder, first, second)
}

/// The int64 `value` times `by`.
pub fn scaled(builder: &mut Builder<'_>, value: ir::Value, by: i64) -> ir::Value {
    staged::scaled(builder, value, by)
}

/// The int64 `first` plus `second`.
pub fn sum(builder: &mut Builder<'_>, first: ir::Value, second: ir::Value) -> ir::Value {
    staged::sum(builder, first, second)
}

/// The int32 low word of the int64 `wide`, which holds an int32 by its fact.
pub fn truncated(builder: &mut Builder<'_>, wide: ir::Value) -> ir::Value {
    staged::truncated(builder, wide)
}

/// Whether the int64 `value` is at least 0, as a boolean byte (a loop's reach over its iterations).
pub fn non_negative(builder: &mut Builder<'_>, value: ir::Value) -> ir::Value {
    staged::non_negative(builder, value)
}

/// The int64 tests `first` and `second` both hold (each is 0 or 1).
pub fn conjoin(
    builder: &mut Builder<'_>,
    first: ir::Value,
    second: ir::Value,
) -> ir::Value {
    staged::conjoin(builder, first, second)
}

/// A count a word holds that its fact proves below 2^31 (a line's length), as its int32.
pub fn count(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::count(builder, word)
}

/// Whether `word` is 0, as a boolean byte (an iterator result's `done`, its line's address null past the last).
pub fn is_null(builder: &mut Builder<'_>, word: ir::Value) -> ir::Value {
    staged::is_null(builder, word)
}
