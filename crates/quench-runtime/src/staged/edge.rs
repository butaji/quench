//! The control edges an instruction's step takes, a leaf the stencil build includes as well.

/// Which of an instruction's two control edges it takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edge {
    /// The jump target.
    Target,
    /// The record leaves the lane run: its activation suspended into its job (`Frame::suspend_await`).
    Leave,
    /// The record switched the running register file: its frame made a suspension that transfers
    /// control to another activation (`Frame::suspend_yield`), which the frame holds for the lane to resume.
    Transfer,
    /// The instruction after this one.
    Following,
    /// The entry a branch table's index picks (`k`, clamped to the default entry): control goes to
    /// the jump record `k` places after the table record.
    Entry(u32),
}

/// What a jump commits before it selects a successor. A register-writing
/// edge cannot be replayed once its row has run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JumpEffect {
    ControlOnly,
    WritesRegisters,
}

#[cfg(not(stencil_build))]
impl JumpEffect {
    /// Derive the effect at specialization time from the operand schema.
    pub const fn of(op: crate::bytecode::Op) -> Self {
        use crate::bytecode::{FieldLayout, InstructionField};
        let a = op.field_layout(InstructionField::A);
        if a.writes_register()
            || matches!(a, FieldLayout::ResultRegister | FieldLayout::LoopWindowBase)
        {
            Self::WritesRegisters
        } else {
            Self::ControlOnly
        }
    }

    /// Where a lane that leaves at this jump's taken edge resumes: the jump `record` itself, which replays it,
    /// where it only selects a successor; its `target` where its row has written registers already.
    pub fn resume<T>(self, record: T, target: T) -> T {
        match self {
            Self::ControlOnly => record,
            Self::WritesRegisters => target,
        }
    }
}

#[test]
fn jump_effect_follows_the_operand_schema_across_frontends() {
    use crate::bytecode::Op;
    for op in [
        Op::CountedLoopPrep,
        Op::CountedLoopStep,
        Op::WasmI32AddImmediateJumpNonZero,
    ] {
        assert_eq!(JumpEffect::of(op), JumpEffect::WritesRegisters);
    }
    for op in [Op::Jump, Op::JumpFalse, Op::JumpTrue] {
        assert_eq!(JumpEffect::of(op), JumpEffect::ControlOnly);
    }
}
