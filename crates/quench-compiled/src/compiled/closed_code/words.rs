//! The layout constants of a string's length word and a closure set's member tag. The sentinel words a closed value
//! holds where it is absent (`ABSENT_INT32`, `NULL_INT32`, `NULL_NUMBER`, `UNDEFINED_WORD`) are defined once in
//! `quench_runtime::staged::closed_numbers` and re-exported here.

pub use quench_runtime::staged::closed_numbers::{ABSENT_INT32, NULL_INT32, NULL_NUMBER, UNDEFINED_WORD};

/// What a closure's record is aligned to, and the low bits of a closure set's word that hold its member's tag, which
/// that alignment frees.
pub const CLOSURE_RECORD_ALIGN: i64 = 16;
pub const CLOSURE_TAG_MASK: i64 = CLOSURE_RECORD_ALIGN - 1;
