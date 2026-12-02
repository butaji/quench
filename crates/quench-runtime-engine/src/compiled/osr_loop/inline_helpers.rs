//! Part of the OSR loop analysis (split out of `osr_loop.rs`).

use super::*;

pub(crate) use quench_runtime::vm::engine_types::InlineGuard;

pub(crate) use quench_runtime::vm::engine_types::InlineFrame;

pub(crate) use quench_runtime::vm::engine_types::Inlining;

/// The capture slot bit an inlined callee's capture read carries (`Inlining::callee_captures`):
/// no function's own depth-0 slot reaches it, which `inline_region` checks.
pub(crate) const CALLEE_CAPTURE: u16 = 1 << 15;
/// The capture slot that carries the activation's `this` into a region whose field reads of
/// `this` read its current slots; no function's slot reaches it.
pub(crate) const THIS_CAPTURE: u16 = CALLEE_CAPTURE - 1;

pub(crate) use quench_runtime::bytecode::unfold::{renamed, returns_result as inlined_returning};

/// The registers an instruction reads as objects: a field read's receiver, an indexed
/// access's array.
pub(crate) fn object_reads(instruction: WideInstruction) -> Option<Register> {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_named_field(opcode) => {
            match instruction.field_lookup()? {
                FieldLookup::Atom { base, .. } => base.register_index(),
                _ => None,
            }
        }
        _ if let Some(array) = array_read(instruction) => Some(array),
        _ => instruction.field_store_register(),
    }
}

/// The register an indexed access, or the coercibility check before one, reads as its array.
pub(crate) fn array_read(instruction: WideInstruction) -> Option<Register> {
    match instruction.op() {
        opcode if quench_runtime::staged::reads_element(opcode) => {
            instruction.operand_b().register_index()
        }
        opcode if quench_runtime::staged::indexes_receiver(opcode) => {
            Some(instruction.register_b())
        }
        _ => None,
    }
}
