//! The primitives of `quench_runtime::staged::machine` as Cranelift instructions, the one place
//! a native tier builds instructions by hand. Everything that has a meaning (a layout, a language
//! rule, a Wasm trap) is a `staged` operation over these. Every tier builds into one `Builder`, so
//! each primitive body exists once; one family per file: scalar, memory, flow, vector, edges.

mod edges;
mod operators;
pub mod flow;
pub mod memory;
pub mod scalar;
pub mod vector;

use crate::builder::Builder;
use crate::types::VECTOR_IR;
use cranelift_codegen::ir::{self, types};
use quench_runtime::staged::machine::{Lane, Machine};

// The builder is the u-jit/AOT projection (Cranelift IR).
quench_runtime::projection!(Builder<'_> => Emit);

impl<'b> Machine for Builder<'b> {
    type Word = ir::Value;
}

/// The Cranelift type of a lane.
fn machine_type(lane: Lane) -> ir::Type {
    match lane {
        Lane::I8 => types::I8,
        Lane::I16 => types::I16,
        Lane::I32 => types::I32,
        Lane::I64 => types::I64,
        Lane::F32 => types::F32,
        Lane::F64 => types::F64,
        Lane::V128 => VECTOR_IR,
    }
}

/// The lane of a Cranelift type; a type that is none of the narrow, float or vector ones is the
/// 64-bit word.
pub fn of_in_lane(ty: ir::Type) -> Lane {
    match ty {
        types::I8 => Lane::I8,
        types::I16 => Lane::I16,
        types::I32 => Lane::I32,
        types::F32 => Lane::F32,
        types::F64 => Lane::F64,
        _ if ty.is_vector() => Lane::V128,
        _ => Lane::I64,
    }
}
