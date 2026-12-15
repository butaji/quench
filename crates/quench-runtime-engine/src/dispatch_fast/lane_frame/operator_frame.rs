//! The frame of an operator row (`RowStep::Arith`, `RowStep::Number`, a comparison jump) and of an element read: a
//! `LaneFrame` in `MODE_OPERATOR`, carrying its record's operand reads, feedback and lane context over the register
//! file. Its `Frame`, property and element answers are the lane frame's, which every mode shares.

use quench_runtime::staged::Arenas;
use super::*;

/// Whether opcode `op`'s row is an operator row, which steps over its own frame (`operator_frame`): a `Binary` or
/// `Unary` (`RowStep::Arith`), a number row (`RowStep::Number`), or a comparison jump, whose `CompareJump` the
/// arithmetic step runs.
pub(crate) const fn operator_frame_row(op: Op) -> bool {
    use quench_runtime::staged::RowStep as R;
    matches!(quench_runtime::staged::row_step(op), R::Arith | R::Number)
        || quench_runtime::staged::compare_jump(op)
}

/// Whether opcode `op`'s row is an element row (`Decoder::Element`), which steps over the operator frame
/// (`LaneFrame::step_element`): its host fallback is its miss sibling (`get_index_miss` / `set_index_miss`).
pub(crate) const fn element_row(op: Op) -> bool {
    matches!(
        op.staged(),
        Some(quench_runtime::bytecode::Decoder::Element)
    )
}

/// The frame of opcode `OP`'s operator row at the record `ip`: its operands unproved, noting operand feedback at
/// `ip` where `notes`, and its pure operators, steady decisions and `typeof` names answered in the lane context `cx`.
#[inline(always)]
pub(crate) fn operator_frame<const OP: u16, const ACC: u8>(
    cx: *mut LaneContext,
    r: Registers,
    ip: super::super::Ip,
    view: Carried,
    notes: bool,
) -> LaneFrame<ACC, MODE_OPERATOR> {
    let mut frame = LaneFrame::new(r, view);
    // SAFETY: `ip` is the running record.
    frame.accumulated = accumulated_register::<OP, ACC>(unsafe { &*ip });
    frame.reads = operand_reads::<OP>(cx);
    frame.feedback = notes.then_some((cx, ip));
    frame.operators = Some(cx);
    frame.decisions = Some(Decisions(cx));
    frame.host = Some(LaneHost { cx, name: None });
    frame
}

/// The constants and plain locals opcode `OP`'s operands may name (`Reads::of_jump`): none for a value row (`Unary`,
/// `IncDec`, `ToNumeric`), whose operands are registers, as the lane frame's value rows read them.
#[inline(always)]
fn operand_reads<const OP: u16>(cx: *mut LaneContext) -> Reads {
    if const {
        matches!(
            LaneFields::<OP>::OPCODE.staged(),
            Some(quench_runtime::bytecode::Decoder::Value)
        )
    } {
        Reads::NONE
    } else {
        Reads::of_jump(cx, None)
    }
}

impl<const ACC: u8, const MODE: u8> LaneFrame<ACC, MODE> {
    /// Opcode `OP`'s operator row stepped over this frame: `step_number` for a number row, else `step_arith`.
    #[inline(always)]
    pub(super) fn step<const OP: u16>(
        &mut self,
        operation: Operation<u64, ()>,
    ) -> Step<u64, LaneControl> {
        self.step_of::<OP, quench_runtime::staged::op_kind::Any_>(operation)
    }

    /// `step` of an instance that steps only operations of kind `KIND` (`op_kind`), known when the instance is
    /// chosen: every other operation's arm folds away, so the instance holds that kind's step alone.
    #[inline(always)]
    pub(super) fn step_of<const OP: u16, KIND: quench_runtime::staged::op_kind::KindGroup>(
        &mut self,
        operation: Operation<u64, ()>,
    ) -> Step<u64, LaneControl> {
        use quench_runtime::staged::RowStep as R;
        let stage = &mut read_stage(self.cx);
        if const {
            matches!(
                quench_runtime::staged::row_step(LaneFields::<OP>::OPCODE),
                R::Number
            )
        } {
            quench_runtime::staged::step_number_of::<KIND, _, _>(stage, self, operation)
        } else {
            quench_runtime::staged::step_arith_of::<KIND, _, _>(stage, self, operation)
        }
    }

    /// The element read's step over this frame (`step_element`).
    #[inline(always)]
    pub(super) fn step_element(&mut self, operation: Operation<u64, ()>) -> Step<u64, LaneControl> {
        quench_runtime::staged::step_element(&mut read_stage(self.cx), self, operation)
    }
}
