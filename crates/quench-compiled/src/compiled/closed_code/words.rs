//! The sentinel words a closed value holds where it is absent (`undefined`, `null`, the int32-or-absent and
//! Number-or-absent encodings), and the layout constants of a string's length word and a closure set's member tag.

/// The word an int32-or-absent value (`undefined` or `null`) holds where it is absent: an int32 is held sign-extended
/// to a word, and this word is no sign-extended int32. Its low half is 0, so ToInt32 of the value (0 for `undefined`
/// and `null`) and its truthiness read the low half alone.
pub const ABSENT_INT32: i64 = i64::MIN;

/// The word an int32-or-absent value holds `null` as, apart from `undefined`'s (`ABSENT_INT32`): no sign-extended
/// int32 either, with a low half of 0 too, so ToInt32 and truthiness read it as `undefined`'s; a relation and
/// arithmetic read it as 0 (`optional_null_zero`).
pub const NULL_INT32: i64 = i64::MIN + (1 << 32);

/// The binary64 a Number-or-absent value holds `null` as: a quiet NaN of its own payload, so the word tells `null`
/// (which a relation and arithmetic read as 0) from `undefined` (the canonical NaN, read as NaN), and every equality
/// with a Number is false for both, as NaN's is. No Number the residual computes carries this payload: its NaNs are
/// the canonical one, and it declines the typed arrays that could build another.
pub const NULL_NUMBER: u64 = quench_runtime::staged::value_encoding::ValueLayout::CANONICAL_NAN | 1;

/// An int32 as the 64-bit integer an edge row's ABI takes.
// `undefined`'s word, and a closure set's record alignment and member tag mask: defined once in the staged rules
// (`staged::closed_access`), which the closed projection reads.
pub use quench_runtime::staged::closed_access::{CLOSURE_RECORD_ALIGN, CLOSURE_TAG_MASK, UNDEFINED_WORD};
