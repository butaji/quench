//! The walk over a Wasm instruction's table, element-segment and data-segment operations, shared by
//! the tiers that lower them: the u-jit (`Emitter`, the callout it emits) and the b-jit (`Rows`,
//! the callout row it places). The walk names each `TableOp` variant once; a sink answers each
//! group of variants in its own terms.

use quench_runtime::bytecode::WideInstruction;
use quench_runtime::staged::wasm_table_ops::TableOp;

/// What a tier makes of each table operation, in its own terms (`Out`). Each method is handed the
/// `pc` and the instruction, from which it reads the registers, the immediate and the bindings
/// its operation names.
pub(super) trait TableSink {
    type Out;

    /// `data.drop` or `elem.drop`: the segment bound at the instruction's immediate is dropped.
    fn drop_segment(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `a = table.get b[c]`, the reference of the element.
    fn get(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `a = table.size b`, or `a = table.grow b`: an i32, the size before the grow or -1.
    fn size_or_grow(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;

    /// `table.set`, `table.fill`, `table.copy`, `table.init` or `memory.init`: a write with no
    /// result.
    fn update(&mut self, pc: usize, instruction: WideInstruction, op: TableOp) -> Self::Out;
}

/// `sink`'s answer for `op` at `pc`, the table operation of `instruction`.
pub(super) fn table<S: TableSink>(
    sink: &mut S,
    pc: usize,
    instruction: WideInstruction,
    op: TableOp,
) -> S::Out {
    match op {
        TableOp::SegmentDrop => sink.drop_segment(pc, instruction, op),
        TableOp::Get => sink.get(pc, instruction, op),
        TableOp::Size | TableOp::Grow => sink.size_or_grow(pc, instruction, op),
        TableOp::Set | TableOp::Fill | TableOp::Copy | TableOp::Init | TableOp::MemoryInit => {
            sink.update(pc, instruction, op)
        }
    }
}
