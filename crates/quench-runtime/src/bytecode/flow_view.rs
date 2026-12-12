//! The registers an instruction reads, derived from the opcode field layouts.
use super::instruction::WideInstruction;
use super::{InstructionField, Operand};

pub(crate) fn used_registers(instruction: WideInstruction) -> Vec<u16> {
    InstructionField::ALL
        .iter()
        .copied()
        .filter_map(|field| {
            let layout = instruction.op().field_layout(field);
            let value = instruction.field_value(field);
            if layout.reads_register() {
                Some(value)
            } else if layout.is_operand_field() {
                Operand(value).register_index()
            } else {
                None
            }
        })
        .collect()
}
