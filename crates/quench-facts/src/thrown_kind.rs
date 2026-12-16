//! The kinds a thrown value takes, the throw edge's kind argument. The driver names a kind by `Thrown::kind`, and the
//! support object reads it (`aot::replay_support::unwind`): this file is their one definition, and it imports nothing.

/// An error record: its class word, then its message's string value (`error_class`'s layout, read by
/// `unwind::describe`).
pub const ERROR_RECORD: i32 = 0;
/// A string value's word, whose text the uncaught line prints.
pub const TEXT: i32 = 1;
/// A Number, passed as its binary64 bits, which the uncaught line prints as `Uncaught` and its text.
pub const NUMBER: i32 = 2;
/// Nil, the value an `error()` with no argument raises, which the uncaught line prints as `nil`.
pub const NIL: i32 = 3;
