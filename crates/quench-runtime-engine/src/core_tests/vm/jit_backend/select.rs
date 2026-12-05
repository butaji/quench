//! The runtime's `vm::jit_backend::select`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::jit_backend::select::*;
mod tests;
