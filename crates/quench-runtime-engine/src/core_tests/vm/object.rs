//! The runtime's `vm::object`, re-exported so the moved tests' `super::` paths read it.
pub(crate) use super::*;
pub(crate) use quench_runtime::vm::object::*;
mod tests;
