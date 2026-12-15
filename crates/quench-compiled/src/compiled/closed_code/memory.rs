//! The frame slots and data symbols a closed function addresses: where a value lives in memory. The
//! tagged-word rules over those addresses are `staged::closed_access`.
use super::*;

use quench_emit::Builder;
use quench_runtime::staged::closed_access::RECORD_WORD_BYTES;
use quench_runtime::staged::emitted_words;
use quench_runtime::staged::lifetime::{Alloc, Region};

/// The alignment of a frame record, as a power of two: its words'.
pub(super) const RECORD_ALIGN_SHIFT: u8 = RECORD_WORD_BYTES.trailing_zeros() as u8;

/// The address of a record of `bytes` in a stack slot of the current function, as a `pointer`: the storage of a record
/// whose lifetime is its activation (`Lifetime::Region`). The slot is freed when the function returns.
pub fn record_slot(
    builder: &mut Builder<'_>,
    proof: Alloc<Region>,
    pointer: ir::Type,
    storage: &crate::compiled::closed::Storage,
) -> ir::Value {
    let bytes = storage.bytes(proof) as u32;
    let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        bytes,
        RECORD_ALIGN_SHIFT,
    ));
    slot_address(builder, pointer, slot)
}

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
