//! The words a closed function's unboxed values hold where the value is absent or tagged (`closed::Rep`): the one
//! home of these words. It names nothing else, so the image support object (`aot/replay_support`) includes this file
//! by path and reads the same words the rows emit.

/// The word an int32-or-absent value (`undefined` or `null`) holds where it is absent: an int32 is held sign-extended
/// to a word, and this word is no sign-extended int32. Its low half is 0, so ToInt32 of the value (0 for `undefined`
/// and `null`) and its truthiness read the low half alone.
pub const ABSENT_INT32: i64 = i64::MIN;

/// The word an int32-or-absent value holds `null` as, apart from `undefined`'s (`ABSENT_INT32`): no sign-extended
/// int32 either, with a low half of 0 too, so ToInt32 and truthiness read it as `undefined`'s; a relation and
/// arithmetic read it as 0 (`optional_null_zero`).
pub const NULL_INT32: i64 = i64::MIN + (1 << 32);

/// `undefined`'s word where a word holds it among objects and `null` (0): apart from `null`'s, so a strict equality
/// tells them apart, and on the first page, so a field access through it faults as through `null`.
pub const UNDEFINED_WORD: i64 = 1;

/// What a closure's record is aligned to, and the low bits of a closure set's word that hold its member's tag, which
/// that alignment frees.
pub const CLOSURE_RECORD_ALIGN: i64 = 16;
pub const CLOSURE_TAG_MASK: i64 = CLOSURE_RECORD_ALIGN - 1;
