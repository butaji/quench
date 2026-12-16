//! The int32 facts one abstract solve (`abstract_flow`) proved: which registers hold an int32
//! before each instruction, as bits, which of them hold an integer that sums exactly, and which
//! instructions a path reaches. The solve records them as it runs each row, so no frame per
//! instruction is kept.

use super::abstract_frame::{AbstractFrame, Slot};
use super::meaning_facts::reads_operator_operands;
use crate::bitset::{BitSet, word_members};
use crate::bytecode::Register;
use crate::bytecode::WideInstruction;
use crate::typed_ir::Type;

/// The largest magnitude an integer may have and still sum exactly, in binary64, with another such integer: both within
/// 2^52 keeps their sum within 2^53.
const EXACT_SUM_BOUND: i64 = 1 << 52;

/// Whether `ty` is an integer type whose members all sum exactly with any other such member (`EXACT_SUM_BOUND`): an
/// int32 is one, and so is a wider integer range within the bound.
pub fn sums_exactly(ty: Type) -> bool {
    exact_range(ty.int_range())
}

fn exact_range(range: Option<crate::typed_ir::IntRange>) -> bool {
    range
        .is_some_and(|range| range.min >= -EXACT_SUM_BOUND && range.max <= EXACT_SUM_BOUND)
}

impl Slot {
    /// Arithmetic can prove integral binary64 values without changing their representation.
    pub(in crate::staged) fn sums_exactly(self) -> bool {
        exact_range(self.integer_range())
    }
}

/// Which registers an open solve records before each instruction. This selects the int32 proofs a view asks for, and is
/// not the backward per-register lattice of `demand` (`demand::Demand`), which the closed solve computes from the solve's frames.
#[derive(Clone, Copy)]
pub enum Demand<'live> {
    /// Plain records ask only about the two operands at an operator or comparison.
    Operands,
    /// Operand proofs with whole-function liveness for this same instruction stream.
    /// Only block inputs whose old value can reach a read contribute to the fixpoint.
    LiveOperands(&'live crate::compile::liveness::RegisterMasks),
    /// A handler can enter between rows, and native exits can expose intermediate values.
    Frame,
}

/// Which registers a solve proved an int32 before each instruction (`Type::INT32`, a defined
/// register), which hold an integer that sums exactly (`sums_exactly`), one row of bits per
/// instruction each, and which instructions a path reaches.
#[derive(Clone)]
pub struct Int32Facts {
    registers: usize,
    reached: BitSet,
    int32: BitSet,
    exact: BitSet,
}

impl Int32Facts {
    pub(super) fn new(instructions: usize, registers: usize) -> Self {
        Self {
            registers,
            reached: BitSet::new(instructions),
            int32: BitSet::new(instructions * registers),
            exact: BitSet::new(instructions * registers),
        }
    }

    /// Records `frame` as the frame before the instruction at `pc`, over what an earlier
    /// transfer of its block recorded. `demand` selects which of its registers are recorded.
    pub(super) fn record(
        &mut self,
        pc: usize,
        frame: &AbstractFrame,
        demand: Demand<'_>,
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
            if slot.sums_exactly() {
                self.exact.insert(row + register);
            } else {
                self.exact.remove(row + register);
            }
        };
        match demand {
            Demand::Frame => {
                for (register, slot) in frame.slots.iter().take(self.registers).enumerate() {
                    record(register, slot);
                }
            }
            Demand::Operands | Demand::LiveOperands(_) if reads_operator_operands(instruction) => {
                for operand in [instruction.operand_b(), instruction.operand_c()] {
                    if let Some(register) = operand.register_index().map(Register::index) {
                        record(register, &frame.slots[register]);
                    }
                }
            }
            Demand::Operands | Demand::LiveOperands(_) => {}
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

    /// Whether `register` holds, before the instruction at `pc`, an integer that sums exactly with
    /// any other `sums_exactly` integer: false where no path reaches `pc`.
    pub fn exact_integer(&self, pc: usize, register: usize) -> bool {
        register < self.registers
            && self.reaches(pc)
            && self.exact.contains(pc * self.registers + register)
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
            WideInstruction::new(Op::Binary, 2, 64, 1, Addition),
            WideInstruction::new(Op::JumpBinaryFalse, 0, 2, constant, 0),
            WideInstruction::new(Op::Return, 1, 0, 0, 0),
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
