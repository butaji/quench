//! Driver primitives for wasm_stages: the raw Cranelift builds its callers used to make themselves.

use super::*;

/// A new block, not yet entered.
pub(crate) fn fresh_block<'b>(b: &mut impl Builds<'b>) -> ir::Block {
    b.function_builder().create_block()
}

/// Gives `block` a parameter of `ty`.
pub(crate) fn add_block_param<'b>(b: &mut impl Builds<'b>, block: ir::Block, ty: ir::Type) {
    b.function_builder().append_block_param(block, ty);
}

/// The parameter `index` of `block`.
pub(crate) fn block_param<'b>(b: &mut impl Builds<'b>, block: ir::Block, index: usize) -> ir::Value {
    b.function_builder().block_params(block)[index]
}

/// Lays `block` out as cold: off the hot path.
pub(crate) fn cold_block<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().set_cold_block(block);
}

/// Continues building at `block`.
pub(crate) fn switch_to<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().switch_to_block(block);
}

/// Continues building at `block`, whose predecessors are all built.
pub(crate) fn enter_sealed<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    switch_to(b, block);
    b.function_builder().seal_block(block);
}

/// A stack slot of `data`.
pub(crate) fn sized_stack_slot<'b>(b: &mut impl Builds<'b>, data: ir::StackSlotData) -> ir::StackSlot {
    b.function_builder().create_sized_stack_slot(data)
}

/// A mutable local of `ty`.
pub(crate) fn new_variable<'b>(b: &mut impl Builds<'b>, ty: ir::Type) -> cranelift_frontend::Variable {
    b.function_builder().declare_var(ty)
}

/// Defines `variable` as `value`.
pub(crate) fn assign_variable<'b>(
    b: &mut impl Builds<'b>,
    variable: cranelift_frontend::Variable,
    value: ir::Value,
) {
    b.function_builder().def_var(variable, value);
}

/// The value `variable` holds where control reaches it.
pub(crate) fn variable_value<'b>(b: &mut impl Builds<'b>, variable: cranelift_frontend::Variable) -> ir::Value {
    b.function_builder().use_var(variable)
}

/// The signature `signature`, declared in the function.
pub(crate) fn declare_signature<'b>(b: &mut impl Builds<'b>, signature: ir::Signature) -> ir::SigRef {
    b.function_builder().import_signature(signature)
}

/// The external function `data`, declared in the function.
pub(crate) fn declare_function<'b>(b: &mut impl Builds<'b>, data: ir::ExtFuncData) -> ir::FuncRef {
    b.function_builder().import_function(data)
}
