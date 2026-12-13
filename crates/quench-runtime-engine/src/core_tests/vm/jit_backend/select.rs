//! The branch pass the compile step runs (`emit_machine::branch_select`), re-exported so the moved tests' `super::` paths read it.
pub(crate) use quench_compiled::compiled::emit_machine::{PASSES, after_branches, convert};
mod tests;
