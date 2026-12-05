//! The runtime's `vm::owner_step`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::owner_step::*;
mod tests;
