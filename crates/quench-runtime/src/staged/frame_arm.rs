//! The arm the frame loop takes for an instruction, one const table over the opcode catalog.
//!
//! The loop matches `FrameArm` as a plain jump table: `arm` is one indexed load of `FRAME_ARMS`,
//! built once at compile time from `frame_arm`, so the loop never decodes a record to pick its
//! arm. Each variant names the arm's opcodes exactly as the loop's former opcode arms did.

use crate::bytecode::{ControlFlowLayout, Op, Traits, WideInstruction};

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
const fn frame_arm_past_fields(op: Op) -> FrameArm {
    match op {
        Op::Binary => FrameArm::Binary,
        Op::NumericAdd | Op::NumericMultiply => FrameArm::NumericArith,
        Op::GetField => FrameArm::GetField,
        Op::GetIndex => FrameArm::GetIndex,
        Op::SetIndex | Op::SetIndexStrict => FrameArm::SetIndex,
        Op::IncDec => FrameArm::IncDec,
        Op::ToNumeric => FrameArm::ToNumeric,
        _ => frame_arm_control(op),
    }
}

/// `frame_arm` of the jump, return and call rows; every other opcode is `Other`. A jump is the row
/// whose flow is `Jump`, and the call is the row carrying `CALL_INVOKE` (its flow `Call` is shared
/// with the spreading and construction forms, which are other arms).
const fn frame_arm_control(op: Op) -> FrameArm {
    if op.is_return() {
        FrameArm::Return
    } else if matches!(op.control_flow_layout(), ControlFlowLayout::Jump) {
        FrameArm::Jump
    } else if op.traits().has(Traits::CALL_INVOKE) {
        FrameArm::Call
    } else {
        FrameArm::Other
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
#[inline]
pub(crate) fn arm(op: Op) -> FrameArm {
    FRAME_ARMS[op as usize]
}

/// Whether a `JumpFalse`/`JumpTrue` record branches on a truthy operand (`JumpTrue`).
#[inline(always)]
pub(crate) fn jump_taken(instruction: WideInstruction) -> bool {
    matches!(
        super::Operation::<(), ()>::decode_flow(instruction, super::DecodeContext::EMPTY),
        Some(super::Operation::JumpIf { taken: true, .. })
    )
}
