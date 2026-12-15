//! Staged queries the residual tier code asks instead of naming opcodes or matching `Operation` variants.
//! Each query asks the record's own opcode, whatever result flags it carries, so the residual tier
//! names no opcode: the staged layer owns the opcode-to-meaning mapping, and the residual reads it here.

use crate::bytecode::{Traits, WideInstruction};

/// Whether `instruction` is a `LoadConst` record, whatever the constant it loads.
pub(crate) fn is_load_const_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_load_const()
}

/// Whether `instruction` makes a call or a construction, which runs code that may reach any object it holds.
pub fn makes_call(instruction: WideInstruction) -> bool {
    let traits = instruction.op().traits();
    traits.has(Traits::MAKES_CALL) || instruction.op().is_construct()
}

/// Whether `instruction` reads `register` in a register or operand field (a window it passes is not such a field).
pub fn reads_register(instruction: WideInstruction, register: crate::bytecode::Register) -> bool {
    read_registers(instruction).contains(&register)
}

/// The registers `instruction` reads in its register and operand fields (a window it passes is not such a field).
pub fn read_registers(instruction: WideInstruction) -> Vec<crate::bytecode::Register> {
    crate::bytecode::used_registers(instruction)
}

/// Whether `instruction` is a `Construct` record.
pub(crate) fn is_construct_opcode(instruction: WideInstruction) -> bool {
    instruction.op().is_construct()
}

/// Whether `instruction` is a `CallMethod` record (a call through its receiver's method).
pub(crate) fn is_method_call_opcode(instruction: WideInstruction) -> bool {
    super::meaning::means(instruction, super::meaning::Meaning::MethodCall)
}
