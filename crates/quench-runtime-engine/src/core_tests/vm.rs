//! The runtime's `vm`, re-exported so the moved tests' `super::` paths read it.
#[allow(unused_imports)]
pub(crate) use super::*;
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::*;
// Names the runtime's `vm` imports privately, which its tests read through `super::`.
#[allow(unused_imports)]
pub(crate) use quench_runtime::heap::{FunctionKind, FunctionRecord, IteratorKind, Native, TableTarget, TypedArrayKind};
#[allow(unused_imports)]
pub(crate) use quench_runtime::vm::engine_types::InstanceContext;
#[allow(unused_imports)]
pub(crate) use std::rc::Rc;
#[allow(unused_imports)]
pub(crate) use quench_runtime::heap::Cell;
mod catch_tests;
mod float_slot_tests;
mod lane_entry_tests;
mod lane_loop_tests;
mod native_frame_tests;
mod shape_stability_tests;
mod owner_step;
mod dispatch_frame;
mod object;
mod snapshot;
mod jit_backend;
mod generator;
mod program_store;
mod tests;
mod wasm;
mod wasm_host;
mod wasm_indirect;
