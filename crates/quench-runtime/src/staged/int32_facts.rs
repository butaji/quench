//! The int32 facts one abstract solve (`abstract_flow`) proved: which registers hold an int32
//! before each instruction, as bits, and which instructions a path reaches. The solve records
//! them as it runs each row, so no frame per instruction is kept.

use super::abstract_frame::{AbstractFrame, Slot};
use super::meaning_facts::reads_operator_operands;
use crate::bytecode::WideInstruction;
use crate::bitset::{BitSet, word_members};
use crate::typed_ir::Type;

/// The observations a view needs from the same fixed point.
#[derive(Clone, Copy)]
pub enum Demand {
    /// Plain records ask only about the two operands at an operator or comparison.
    Operands,
    /// A handler can enter between rows, and native exits can expose intermediate values.
    Frame,
}

/// Which registers a solve proved an int32 before each instruction (`Type::INT32`, a defined
/// register), one row of bits per instruction, and which instructions a path reaches.
#[derive(Clone)]
pub struct Int32Facts {
    registers: usize,
    reached: BitSet,
    int32: BitSet,
}

impl Int32Facts {
    pub(super) fn new(instructions: usize, registers: usize) -> Self {
        Self {
            registers,
            reached: BitSet::new(instructions),
            int32: BitSet::new(instructions * registers),
        }
    }

    /// Records `frame` as the frame before the instruction at `pc`, over what an earlier
    /// transfer of its block recorded.
    pub(super) fn record(
        &mut self,
        pc: usize,
        frame: &AbstractFrame,
        demand: Demand,
        instruction: WideInstruction,
    ) {
        self.reached.insert(pc);
        let row = pc * self.registers;
        let mut record = |register: usize, slot: &Slot| {
            if slot.ty != Type::NEVER && slot.ty.is_subtype(Type::INT32) {
                self.int32.insert(row + register);
            } else {
                self.int32.remove(row + register);
            }
        };
        match demand {
            Demand::Frame => {
                for (register, slot) in frame.slots.iter().enumerate() {
                    record(register, slot);
                }
            }
            Demand::Operands if reads_operator_operands(instruction) => {
                for operand in [instruction.operand_b(), instruction.operand_c()] {
                    if let Some(register) = operand.register_index().map(Register::index) {
                        record(register, &frame.slots[register]);
                    }
                }
            }
            Demand::Operands => {}
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.int32.is_empty()
    }

    /// Project just the extra proofs onto registers. Keep the rows packed
    /// across word boundaries, visiting individual bits only in the difference.
    pub(super) fn additional_registers(&self, proved: &Self, permitted: &BitSet) -> BitSet {
        let mut registers = BitSet::new(permitted.len());
        let words = self.int32.words().iter().zip(proved.int32.words());
        for (index, (&assumed, &known)) in words.enumerate() {
            for bit in word_members(index, assumed & !known) {
                let register = bit % self.registers;
                if permitted.contains(register) {
                    registers.insert(register);
                }
            }
        }
        registers
    }

    /// Whether a path reaches the instruction at `pc`.
    pub fn reaches(&self, pc: usize) -> bool {
        self.reached.contains(pc)
    }

    /// Whether `register` holds an int32 before the instruction at `pc`: false where no path
    /// reaches `pc` or none defined the register.
    pub fn holds(&self, pc: usize, register: usize) -> bool {
        register < self.registers
            && self.reaches(pc)
            && self.int32.contains(pc * self.registers + register)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::{Op, Operand};
    use crate::typed_ir::IntRange;
    use crate::vm::operations::binary_operator::Addition;

    #[test]
    fn operand_projection_overwrites_only_demanded_facts_across_visits() {
        let constant = Operand::constant(0).unwrap().0;
        let code = [
            WideInstruction::new(Op::Binary, Register::from_raw(2), Register::from_raw(64), Register::from_raw(1), Addition),
            WideInstruction::new(Op::JumpBinaryFalse, Register::from_raw(0), Register::from_raw(2), constant, 0),
            WideInstruction::new(Op::Return, Register::from_raw(1), Register::from_raw(0), Register::from_raw(0), 0),
        ];
        let mut frame = AbstractFrame::new(65, Slot::ANY);
        let mut facts = Int32Facts::new(code.len(), frame.slots.len());
        frame.slots.fill(Slot::of_ints(IntRange { min: 1, max: 2 }));
        for (pc, instruction) in code.into_iter().enumerate() {
            facts.record(pc, &frame, Demand::Operands, instruction);
            assert!(facts.reaches(pc));
            for register in 0..frame.slots.len() {
                let demanded = matches!((pc, register), (0, 64 | 1) | (1, 2));
                assert_eq!(facts.holds(pc, register), demanded);
            }
        }
        frame.slots[64] = Slot::ANY;
        facts.record(0, &frame, Demand::Operands, code[0]);
        assert!(!facts.holds(0, 64));
        assert!(facts.holds(0, 1));
        assert!(facts.holds(1, 2));
    }
}
