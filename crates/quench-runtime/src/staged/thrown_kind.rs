//! The kinds a thrown value takes, the throw edge's kind argument. The driver names a kind by `Thrown::kind`, and the
//! support object reads it (`aot::replay_support::unwind`): this file is their one definition, and it imports nothing.

/// An error record: a class word, then its message's bytes and length (`unwind::describe`). The solve names none, so
/// only the support object's own faults pass it.
#[allow(dead_code)]
pub const ERROR_RECORD: i32 = 0;
/// A string value's word, whose text the uncaught line prints.
pub const TEXT: i32 = 1;
/// A Number, passed as its binary64 bits, which the uncaught line prints as `Uncaught` and its text.
pub const NUMBER: i32 = 2;
