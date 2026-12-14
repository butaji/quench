//! The runtime's `vm`, re-exported so the moved tests' `super::` paths read it.
pub(crate) use super::*;
pub(crate) use quench_runtime::vm::*;
// Names the runtime's `vm` imports privately, which its tests read through `super::`.
pub(crate) use quench_runtime::heap::Cell;
pub(crate) use quench_runtime::heap::{
    FunctionKind, FunctionRecord, IteratorKind, Native, TableTarget, TypedArrayKind,
};
pub(crate) use quench_runtime::vm::engine_types::InstanceContext;
pub(crate) use std::rc::Rc;
mod catch_tests;
mod dispatch_frame;
mod generator;
mod jit_backend;
mod lane_entry_tests;
mod lane_loop_tests;
mod native_frame_tests;
mod object;
mod owner_step;
mod program_store;
mod shape_stability_tests;
mod snapshot;
mod tests;
mod wasm;
mod wasm_host;
mod wasm_indirect;
mod index;
mod storage_tests;
