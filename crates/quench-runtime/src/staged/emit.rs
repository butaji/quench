//! The instructions a tier emits when it lowers a unit. Staged names their opcodes, so a lowering
//! builds the record of a row here and never names an opcode itself.

use crate::bytecode::{Op, Register, WideInstruction};

/// A marker that does nothing: an inlined call's admission point.
pub(crate) fn nop() -> WideInstruction {
    WideInstruction::new(Op::Nop, 0, 0, 0, 0)
}

/// Continue at `target`.
#[inline]
pub(crate) fn jump(target: u32) -> WideInstruction {
    WideInstruction::new(Op::Jump, 0, 0, 0, target)
}

/// Copy register `source` into `destination`.
#[inline]
pub(crate) fn move_register(destination: Register, source: Register) -> WideInstruction {
    WideInstruction::new(Op::Move, destination, source, 0, 0)
}

/// A call through its callee register `b`, with the window and immediate of its arguments.
#[inline]
pub(crate) fn call(a: Register, b: Register, c: Register, imm: u32) -> WideInstruction {
    WideInstruction::new(Op::Call, a, b, c, imm)
}

/// A construction with its callee in `b` and its arguments' window in `c`.
#[inline]
pub(crate) fn construct(a: Register, b: Register, c: Register, imm: u32) -> WideInstruction {
    WideInstruction::new(Op::Construct, a, b, c, imm)
}

/// A named read of the lookup `imm` (its cache site and atom) into `a`, from base `b`.
#[inline]
pub(crate) fn get_field(a: Register, b: Register, c: Register, imm: u32) -> WideInstruction {
    WideInstruction::new(Op::GetField, a, b, c, imm)
}
