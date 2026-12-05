//! The arm the frame loop takes for an instruction, one const table over the opcode catalog.
//!
//! The loop matches `FrameArm` as a plain jump table: `arm` is one indexed load of `FRAME_ARMS`,
//! built once at compile time from `frame_arm`, so the loop never decodes a record to pick its
//! arm. Each variant names the arm's opcodes exactly as the loop's former opcode arms did.

use crate::bytecode::{Op, WideInstruction};

/// The arm of the frame loop an opcode takes; `Other` is every opcode no arm names.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum FrameArm {
    Other,
    /// `LoadLocalPlain`.
    LoadLocalPlain,
    /// `StoreLocalPlain`.
    StoreLocalPlain,
    /// `Move`.
    Move,
    /// `LoadConst`.
    ConstLoad,
    /// `LoadCapture`.
    LoadCapture,
    /// `JumpFalse`, `JumpTrue`.
    JumpIf,
    /// `JumpBinaryFalse`.
    CompareJump,
    /// `SetField`, `SetFieldStrict`, `SetThisField`, `SetThisFieldStrict`.
    FieldStore,
    /// `Binary`.
    Binary,
    /// `NumericAdd`, `NumericMultiply`.
    NumericArith,
    /// `GetField`.
    GetField,
    /// `GetIndex`.
    GetIndex,
    /// `SetIndex`.
    SetIndex,
    /// `IncDec`.
    IncDec,
    /// `ToNumeric`.
    ToNumeric,
    /// `Jump`.
    Jump,
    /// `Return`.
    Return,
    /// `Call`.
    Call,
}

/// The loop arm of `op`.
// HAND-WRITTEN [list JumpTrue; dispatches per opcode or row]
// Why: maps the local, move, jump and field opcodes to frame arms by hand, before the past-fields match.
// Delete by: a frame arm query on the staged row in staged/ should answer the arm; this match moves into the staged table.
pub(crate) const fn frame_arm(op: Op) -> FrameArm {
    match op {
        Op::LoadLocalPlain => FrameArm::LoadLocalPlain,
        Op::StoreLocalPlain => FrameArm::StoreLocalPlain,
        Op::Move => FrameArm::Move,
        Op::LoadConst => FrameArm::ConstLoad,
        Op::LoadCapture => FrameArm::LoadCapture,
        Op::JumpFalse | Op::JumpTrue => FrameArm::JumpIf,
        Op::JumpBinaryFalse => FrameArm::CompareJump,
        Op::SetField | Op::SetFieldStrict | Op::SetThisField | Op::SetThisFieldStrict => {
            FrameArm::FieldStore
        }
        _ => frame_arm_past_fields(op),
    }
}

/// `frame_arm` past its local, jump and field rows: the arithmetic and index rows, then the
/// control and call rows.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: maps arithmetic, field, index and call opcodes to frame arms by hand.
// Delete by: the staged rows should carry their frame arm; a staged table lookup replaces this match.
const fn frame_arm_past_fields(op: Op) -> FrameArm {
    match op {
        Op::Binary => FrameArm::Binary,
        Op::NumericAdd | Op::NumericMultiply => FrameArm::NumericArith,
        Op::GetField => FrameArm::GetField,
        Op::GetIndex => FrameArm::GetIndex,
        Op::SetIndex => FrameArm::SetIndex,
        Op::IncDec => FrameArm::IncDec,
        Op::ToNumeric => FrameArm::ToNumeric,
        _ => frame_arm_control(op),
    }
}

/// `frame_arm` of the jump, return and call rows; every other opcode is `Other`.
// HAND-WRITTEN [dispatches per opcode or row]
// Why: maps the jump, return and call opcodes to frame arms by hand.
// Delete by: the staged control rows should carry their frame arm; a staged table lookup replaces this match.
const fn frame_arm_control(op: Op) -> FrameArm {
    match op {
        Op::Jump => FrameArm::Jump,
        Op::Return => FrameArm::Return,
        Op::Call => FrameArm::Call,
        _ => FrameArm::Other,
    }
}

/// `frame_arm` of every opcode, indexed by the opcode's catalog index.
pub(crate) const FRAME_ARMS: [FrameArm; Op::COUNT] = {
    let mut table = [FrameArm::Other; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(op) = Op::from_index(index) {
            table[index] = frame_arm(op);
        }
        index += 1;
    }
    table
};

/// The loop arm of an instruction's opcode: one indexed load of `FRAME_ARMS`.
#[inline(always)]
pub(crate) fn arm(op: Op) -> FrameArm {
    FRAME_ARMS[op as usize]
}

/// Whether a `JumpFalse`/`JumpTrue` record branches on a truthy operand (`JumpTrue`).
#[inline(always)]
// HAND-WRITTEN [list JumpTrue]
// Why: tests for the JumpTrue opcode by hand to decide whether the jump is taken.
// Delete by: a taken query on the staged jump row in staged/ should answer it; the instruction should decode to that row.
pub(crate) fn jump_taken(instruction: WideInstruction) -> bool {
    instruction.op() == Op::JumpTrue
}
