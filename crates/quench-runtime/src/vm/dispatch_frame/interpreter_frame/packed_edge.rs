//! A taken edge establishes the exact instruction window. Project its
//! staged recurrence over the live frame without allocating a lane table.
use super::*;
use crate::bytecode::Op;
use crate::staged::induction::{BACK_EDGE_BATCH, RelationalAdd};
use crate::vm::dispatch_frame::GeneralLoop;

impl Vm {
    /// Only complete, non-throwing iterations are consumed. The next
    /// general iteration polls interrupts and executes the header again.
    pub(in crate::vm::dispatch_frame) fn repeat_packed_edge(
        &mut self,
        s: &GeneralLoop<'_>,
        latch: usize,
    ) -> Option<u32> {
        let cursor = s.cursor;
        let jump = cursor.instruction(latch);
        let header = s.pc;
        let width = latch - header + 1;
        if !matches!((width, jump.op()), (2, Op::CountedLoopStep) | (4, Op::Jump)) {
            return None;
        }
        let mut stage = self.heap_reads().reading_stage();
        let mut frame = InterpreterFrame::over(self, s.residual(), s.frame, latch + 1, false, jump);
        let constants = self.programs.constants(cursor.program);
        let delta = |op: Operand| constants.get(usize::from(op.constant_index()?))?.as_int();
        let code = s.residual().function(cursor.function as usize);
        let first = code.instruction_at(header);
        if first.writes_current_this() {
            return None;
        }
        if width == 2 {
            let update = Operation::<u64, ()>::decode_generic(first)?;
            let edge =
                Operation::CountedLoop(crate::staged::counted_loop::CountedLoop::decode(jump)?);
            edge.repeat_add(&mut stage, &mut frame, update, delta, BACK_EDGE_BATCH)
        } else {
            let update = code.instruction_at(header + 1);
            let step = code.instruction_at(header + 2);
            if update.writes_current_this() || step.writes_current_this() {
                return None;
            }
            RelationalAdd::script(first, update, step)?.repeat(
                &mut stage,
                &mut frame,
                delta,
                BACK_EDGE_BATCH,
            )
        }
    }
}
