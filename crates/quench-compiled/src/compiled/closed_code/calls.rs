//! The calls a closed function makes: plain, protected by a handler, through a class set's dispatch table.
use super::*;
use crate::compiled::emit_machine::of_in_lane;
use quench_emit::Builder;
use quench_runtime::staged::closed_access::{RECORD_WORD_BYTES, store_record};
use super::memory::slot_address;

/// Calls `callee` with `arguments`: its results.
pub fn call(
    builder: &mut Builder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let passed = passed(builder, callee, arguments);
    quench_runtime::staged::closed_access::call(builder, callee, &passed)
}

/// The alignment of an argument record, as a power of two: its words'.
const RECORD_ALIGN_SHIFT: u8 = RECORD_WORD_BYTES.trailing_zeros() as u8;

/// What a call of `callee` passes for `arguments`: themselves, or, where `callee` keeps every register (`preserve_all`,
/// a rare path's row through its trampoline), the address of a frame record of them, its one parameter. Such a call
/// clobbers nothing and fixes one register, so a value live across it keeps its register on the paths that skip it.
fn passed(
    builder: &mut Builder<'_>,
    callee: ir::FuncRef,
    arguments: &[ir::Value],
) -> Vec<ir::Value> {
    let signature = &builder.func().dfg.signatures[builder.func().dfg.ext_funcs[callee].signature];
    if signature.call_conv != ir::CallConv::PreserveAll {
        return arguments.to_vec();
    }
    let pointer = signature.params[0].value_type;
    let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        RECORD_WORD_BYTES * arguments.len() as u32,
        RECORD_ALIGN_SHIFT,
    ));
    store_record(builder, slot, of_in_lane(pointer), arguments);
    vec![slot_address(builder, pointer, slot)]
}
