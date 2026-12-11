//! The runtime's `compile`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::compile::*;
mod ast;
mod object_registers;
mod rewrite;
