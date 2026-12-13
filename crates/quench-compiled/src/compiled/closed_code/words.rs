//! The sentinel words a closed value holds where it is absent and the layout constants of a closure set's member tag:
//! defined once in the staged rules (`staged::closed_numbers`, `staged::closed_access`), which the closed projection reads.

pub use quench_runtime::staged::closed_access::{CLOSURE_RECORD_ALIGN, CLOSURE_TAG_MASK};
pub use quench_runtime::staged::closed_numbers::{ABSENT_INT32, NULL_INT32, NULL_NUMBER, UNDEFINED_WORD};
