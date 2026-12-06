//! The runtime's `vm::wasm_indirect`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::wasm_indirect::*;
mod tests;
