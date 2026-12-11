//! The frame slots, data symbols and tagged words a closed function addresses: where a value lives in memory
//! and the tag its pointer carries.
use super::*;
use crate::compiled::emit_machine::{of_in_lane, raw};
use cranelift_codegen::ir::{InstBuilder, MemFlagsData};
use cranelift_frontend::FunctionBuilder;
use quench_runtime::staged::machine::{Binary, MachineAccess, MachineScalar};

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
    raw(builder).raw_load(of_in_lane(pointer), MemFlagsData::trusted(), address, 0)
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
    raw(builder).raw_binary_imm(Binary::Or, word, tag)
}

/// A closure set's word as its member's tag and its record's address.
pub fn untagged(builder: &mut FunctionBuilder<'_>, word: ir::Value) -> (ir::Value, ir::Value) {
    let machine = raw(builder);
    let tag = machine.raw_binary_imm(Binary::And, word, CLOSURE_TAG_MASK);
    let record = machine.raw_binary_imm(Binary::And, word, !CLOSURE_TAG_MASK);
    (tag, record)
}
