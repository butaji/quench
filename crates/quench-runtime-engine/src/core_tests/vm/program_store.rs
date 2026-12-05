//! The runtime's `vm::program_store`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::program_store::*;
// Profiled builds deliberately disable JS function tiers (`Vm::tier_may_run`).
#[cfg(not(quench_profiled))]
mod lane_diagnostic_tests;
