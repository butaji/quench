//! Driver primitives for slots: the raw Cranelift builds its callers used to make themselves.

use super::*;

/// Continues building at `block` before its predecessors are all built: it is sealed later.
pub(crate) fn switch_open<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().switch_to_block(block);
}

/// Seals `block`: every predecessor of it is built.
pub(crate) fn seal<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().seal_block(block);
}

/// Lays `block` out of line, after the blocks it does not share a cold path with.
pub(crate) fn mark_cold<'b>(b: &mut impl Builds<'b>, block: ir::Block) {
    b.function_builder().set_cold_block(block);
}

/// A parameter of Cranelift type `kind` added to `block`: the word it holds once `block` is entered.
pub(crate) fn block_param_of_type<'b>(b: &mut impl Builds<'b>, block: ir::Block, kind: ir::Type) -> ir::Value {
    b.function_builder().append_block_param(block, kind)
}
