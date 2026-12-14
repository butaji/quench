//! The frame slots and data symbols a closed function addresses: where a value lives in memory. The
//! tagged-word rules over those addresses are `staged::closed_access`.
use super::*;

use quench_emit::Builder;

/// The address of the frame slot `slot`.
pub fn slot_address(
    builder: &mut Builder<'_>,
    pointer: ir::Type,
    slot: ir::StackSlot,
) -> ir::Value {
    builder.pointer_slot(pointer, slot)
}

/// The address of the data symbol `symbol`.
pub fn data_address(
    builder: &mut Builder<'_>,
    pointer: ir::Type,
    symbol: ir::GlobalValue,
) -> ir::Value {
    builder.pointer_symbol(pointer, symbol)
}
