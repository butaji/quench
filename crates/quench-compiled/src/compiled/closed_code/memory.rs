//! The frame slots and data symbols a closed function addresses: where a value lives in memory. The
//! tagged-word rules over those addresses are `staged::closed_access`.
use super::*;

use quench_emit::Builder;
use quench_runtime::staged::emitted_words;

/// The address of the frame slot `slot`, as a `pointer`.
pub fn slot_address(
    builder: &mut Builder<'_>,
    pointer: ir::Type,
    slot: ir::StackSlot,
) -> ir::Value {
    emitted_words::slot_pointer(builder, crate::compiled::emit_machine::of_in_lane(pointer), slot)
}

/// The address of the data symbol `symbol`.
pub fn data_address(
    builder: &mut Builder<'_>,
    pointer: ir::Type,
    symbol: ir::GlobalValue,
) -> ir::Value {
    emitted_words::symbol_pointer(builder, crate::compiled::emit_machine::of_in_lane(pointer), symbol)
}
