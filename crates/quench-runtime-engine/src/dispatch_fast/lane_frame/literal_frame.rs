//! The frame of a literal row (`RowStep::Literal`): a `LaneFrame` in `MODE_LITERAL`, whose allocations and element
//! definitions are made in the lane context, over the window scope its record names (`scope`).

use quench_runtime::staged::Arenas;
use super::*;

/// Whether opcode `op`'s row is a literal row, which steps over its own frame (`literal_step`).
pub(crate) const fn literal_row(op: Op) -> bool {
    matches!(
        quench_runtime::staged::row_step(op),
        quench_runtime::staged::RowStep::Literal
    )
}

/// The step of opcode `OP`'s literal row (`RowStep::Literal`) at the record `ip`, over its own frame. A closure made
/// in a window whose names resolve through its scope (`FLAG`, `scope_reads`) is made over that scope.
#[inline(always)]
pub(crate) fn literal_step<const OP: u16, const ACC: u8, const FLAG: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
    operation: Operation<u64, ()>,
) -> Step<u64, LaneControl> {
    // SAFETY: `ip` is the running record.
    let record = unsafe { &*ip };
    let mut frame = LaneFrame::<ACC, MODE_LITERAL>::new(r, view);
    frame.accumulated = accumulated_register::<OP, ACC>(record);
    frame.host = Some(LaneHost { cx, name: None });
    frame.scope = scope_reads::<FLAG>(cx, ip, record);
    quench_runtime::staged::step_literal(
        &mut read_stage(cx),
        &mut frame,
        operation,
    )
}
