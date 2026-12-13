//! Driver primitives for wasm_flow: the raw Cranelift builds its callers used to make themselves.

use super::*;

/// Enters the function's entry block, sealed, and returns its parameters.
pub(crate) fn enter_sealed<'b>(b: &mut impl Builds<'b>) -> Vec<ir::Value> {
    let (entry, parameters) = quench_runtime::vm::jit_backend::builder::enter(b.function_builder());
    b.function_builder().seal_block(entry);
    parameters
}

/// Continues building into `block` without sealing it: its predecessors may still follow.
pub(crate) fn open_block<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().switch_to_block(block);
}

/// A new block that no hot path enters, marked cold for the code layout.
pub(crate) fn cold_block<'b>(b: &mut impl Builds<'b>) -> ir::Block {
    let block = b.function_builder().create_block();
    b.function_builder().set_cold_block(block);
    block
}

/// Seals every block of the function, once all its predecessors are known.
pub(crate) fn seal_every_block<'b>(b: &mut impl Builds<'b>) {
    b.function_builder().seal_all_blocks();
}

/// Defines `variable` as `value`.
pub(crate) fn define_variable<'b>(
    b: &mut impl Builds<'b>,
    variable: cranelift_frontend::Variable,
    value: ir::Value,
) {
    b.function_builder().def_var(variable, value);
}

/// Imports `signature` into the function, returning its reference.
pub(crate) fn imported_signature<'b>(b: &mut impl Builds<'b>, signature: ir::Signature) -> ir::SigRef {
    b.function_builder().import_signature(signature)
}

/// A stack slot of `bytes` bytes, aligned to `1 << align_shift`.
pub(crate) fn explicit_slot<'b>(
    b: &mut impl Builds<'b>,
    bytes: u32,
    align_shift: u8,
) -> ir::StackSlot {
    b.function_builder().create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        bytes,
        align_shift,
    ))
}
