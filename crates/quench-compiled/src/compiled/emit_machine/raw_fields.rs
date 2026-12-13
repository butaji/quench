//! Driver primitives for fields: the raw Cranelift builds its callers used to make themselves.

use super::*;

/// A new block of the function.
pub(crate) fn new_block<'b>(b: &mut impl Builds<'b>) -> ir::Block {
    b.function_builder().create_block()
}

/// A new block the layout keeps off the hot path.
pub(crate) fn cold_block<'b>(b: &mut impl Builds<'b>) -> ir::Block {
    let block = new_block(b);
    b.function_builder().set_cold_block(block);
    block
}

/// A new block with one parameter of `ty`, and that parameter's value.
pub(crate) fn block_with_param<'b>(
    b: &mut impl Builds<'b>,
    ty: ir::Type,
) -> (ir::Block, ir::Value) {
    let block = new_block(b);
    let param = b.function_builder().append_block_param(block, ty);
    (block, param)
}

/// Makes `block` the current block once all its predecessors are built.
pub(crate) fn enter_sealed<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    let builder = b.function_builder();
    builder.switch_to_block(block);
    builder.seal_block(block);
}

/// Makes `block` the current block while predecessors may still be added.
pub(crate) fn enter_unsealed<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().switch_to_block(block);
}

/// A new variable of Cranelift type `ty`.
pub(crate) fn new_var<'b>(
    b: &mut impl Builds<'b>,
    ty: ir::Type,
) -> cranelift_frontend::Variable {
    b.function_builder().declare_var(ty)
}

/// The current value of `variable`.
pub(crate) fn read_var<'b>(
    b: &mut impl Builds<'b>,
    variable: cranelift_frontend::Variable,
) -> ir::Value {
    b.function_builder().use_var(variable)
}

/// Defines `variable` as `value` from here on.
pub(crate) fn write_var<'b>(
    b: &mut impl Builds<'b>,
    variable: cranelift_frontend::Variable,
    value: ir::Value,
) {
    b.function_builder().def_var(variable, value);
}
