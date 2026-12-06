//! The runtime's `vm::object`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::object::*;
mod tests;
