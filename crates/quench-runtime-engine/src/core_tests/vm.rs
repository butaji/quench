//! The runtime's `vm`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::*;
// Names the runtime's `vm` imports privately, which its tests read through `super::`.
#[allow(unused_imports)]
pub(crate) use quench_runtime::heap::Cell;
#[allow(unused_imports)]
pub(crate) use quench_runtime::heap::{
    FunctionKind, FunctionRecord, IteratorKind, Native, TableTarget, TypedArrayKind,
};
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::engine_types::InstanceContext;
#[allow(unused_imports)]
pub(crate) use std::rc::Rc;
mod catch_tests;
mod dispatch_frame;
mod float_slot_tests;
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
