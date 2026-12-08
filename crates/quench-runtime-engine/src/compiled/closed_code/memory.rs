//! The frame slots, data symbols and tagged words a closed function addresses: where a value lives in memory
//! and the tag its pointer carries.
use super::*;
use cranelift_codegen::ir::InstBuilder;
use cranelift_frontend::FunctionBuilder;

/// The address of the frame slot `slot`.
pub fn slot_address(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    slot: ir::StackSlot,
) -> ir::Value {
    builder.ins().stack_addr(pointer, slot, 0)
}

/// The word an edge row wrote at `address`, a frame slot's (an out parameter, trusted: the frame owns it).
pub fn slot_word(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    address: ir::Value,
) -> ir::Value {
    builder.ins().load(
        pointer,
        cranelift_codegen::ir::MemFlagsData::trusted(),
        address,
        0,
    )
}

/// The address of the data symbol `symbol`.
pub fn data_address(
    builder: &mut FunctionBuilder<'_>,
    pointer: ir::Type,
    symbol: ir::GlobalValue,
) -> ir::Value {
    builder.ins().symbol_value(pointer, symbol)
}

/// The word of a closure set's member (`tag` in 1..=`CLOSURE_TAG_MASK`): the record address `word`
/// (`CLOSURE_RECORD_ALIGN`-aligned, 0 for a closure with no record) with the member's tag in its low bits.
pub fn tagged(builder: &mut FunctionBuilder<'_>, word: ir::Value, tag: i64) -> ir::Value {
    builder.ins().bor_imm_s(word, tag)
}

/// A closure set's word as its member's tag and its record's address.
pub fn untagged(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> (ir::Value, ir::Value) {
    let tag = builder.ins().band_imm_s(word, CLOSURE_TAG_MASK);
    let record = builder.ins().band_imm_s(word, !CLOSURE_TAG_MASK);
    (tag, record)
}
