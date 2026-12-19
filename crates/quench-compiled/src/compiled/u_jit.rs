//! Online Cranelift loop-region compiler (`Depth::Full`, `u-jit`) over `Emit` + `staged::step`.
//!
//! Specializes hot JS and Lua loop bodies into register-resident SSA machine code using
//! `quench_runtime::staged` operations on `Emit`, keeping loop-carried numbers in Cranelift
//! `I32`/`F64` SSA variables and hoisting invariant receiver shape and dense array guards
//! into the loop preheader.

mod body;
pub mod calls;
pub mod deopt;
mod emit_loop;
mod exit;
mod fast_ops;
mod frame;
mod inline;
pub mod input;
mod plan;
mod property;

use quench_compiled_prelude::*;

mod quench_compiled_prelude {
    pub(super) use super::super::object_slots::Emit;
    pub(super) use super::super::{Crossing, NativeCompileRejection, NativeFieldLoad};
}

pub use body::UjitBodyVm;
pub use input::{LoopSnapshot, admit_and_snapshot};

/// Output of background Cranelift compilation for a `Depth::Full` loop region.
pub struct UjitLowered {
    pub stable: super::region_facts::StableFacts,
    pub roots: quench_runtime::folded_roots::FoldedRoots,
    pub clif: Option<String>,
    pub exits: usize,
    pub code: Result<Vec<u8>, NativeCompileRejection>,
    pub fast_offset: Option<usize>,
}

/// Compiles `snapshot` into executable machine code on a background thread.
pub fn compile_snapshot(snapshot: LoopSnapshot) -> Option<UjitLowered> {
    Some(emit_loop::compile_loop(snapshot))
}
