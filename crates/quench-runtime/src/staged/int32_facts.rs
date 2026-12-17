//! The int32 facts one abstract solve (`abstract_flow`) proved: which registers hold an int32
//! before each instruction, as bits, and which
//! instructions a path reaches. The solve records them as it runs each row, so no frame per
//! instruction is kept.

use super::abstract_frame::{AbstractFrame, Slot};
use super::meaning_facts::reads_operator_operands;
use crate::bitset::{BitSet, word_members};
use std::num::NonZeroU16;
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
    /// All operand readers retire together. They need no independent static
    /// basis when the body has no placement consumers. Only the solved
    /// region reports visits. Independent setup and output regions may be omitted.
    ReactiveOperands(&'live crate::compile::liveness::RegisterMasks),
    /// A handler can enter between rows, and native exits can expose intermediate values.
    Frame,
}

/// Which registers a solve proved an int32 before each instruction (`Type::INT32`, a defined
/// register) and which instructions a path reaches. Exact sums are derived
/// from the closed solve’s snapshots by the demand fold.
#[derive(Clone)]
pub struct Int32Facts {
    registers: usize,
    reached: BitSet,
    proofs: Proofs,
}

// A register operand has a 14-bit payload. One-based numbering leaves
// zero for an absent proof, including a constant or an unknown operand.
type Pair = [Option<NonZeroU16>; 2];

#[derive(Clone)]
enum Proofs {
    Frame(BitSet),
    Operands(BitSet),
    Pairs(Vec<Pair>),
}

fn proven(slot: &Slot) -> bool {
    slot.ty.is_int32()
}

impl Int32Facts {
    pub(super) fn new(instructions: usize, registers: usize, demand: Demand<'_>) -> Self {
        let bits = || BitSet::new(instructions * registers);
        let proofs = match demand {
            Demand::Frame => Proofs::Frame(bits()),
            _ if registers <= size_of::<Pair>() * 8 => Proofs::Operands(bits()),
            _ => Proofs::Pairs(vec![[None; 2]; instructions]),
        };
        Self { registers, reached: BitSet::new(instructions), proofs }
    }

    /// Each visit replaces the previous proof, even if a loop lost precision.
    pub(super) fn record(&mut self, pc: usize, frame: &AbstractFrame, instruction: WideInstruction) {
        // Each row starts empty. Only a revisit can revoke a previous proof.
        let first_visit = self.reached.insert(pc);
        let inputs = || {
            [instruction.operand_b(), instruction.operand_c()]
                .map(|operand| operand.register_index().map(Register::index))
        };
        match &mut self.proofs {
            Proofs::Frame(bits) => {
                let start = pc * self.registers;
                if !first_visit {
                    bits.clear_range(start..start + self.registers);
                }
                for (register, slot) in frame.slots.iter().enumerate() {
                    if proven(slot) {
                        bits.insert(start + register);
                    }
                }
            }
            _ if !reads_operator_operands(instruction) => {}
            Proofs::Operands(bits) => {
                for reg in inputs().into_iter().flatten() {
                    write(bits, pc * self.registers + reg, &frame.slots[reg], first_visit);
                }
            }
            Proofs::Pairs(rows) => {
                rows[pc] = inputs().map(|input| {
                    let reg = input?;
                    proven(&frame.slots[reg]).then(|| NonZeroU16::new(reg as u16 + 1).unwrap())
                });
            }
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        match &self.proofs {
            Proofs::Frame(bits) | Proofs::Operands(bits) => bits.is_empty(),
            Proofs::Pairs(rows) => rows.iter().all(|row| *row == [None; 2]),
        }
    }

    pub(super) fn additional_registers(&self, proved: Option<&Self>, permitted: &BitSet) -> BitSet {
        let mut registers = BitSet::new(permitted.len());
        let mut mark = |register| {
            if permitted.contains(register) {
                registers.insert(register);
            }
        };
        match &self.proofs {
            Proofs::Frame(bits) | Proofs::Operands(bits) => {
                let known = proved.map(|p| match &p.proofs {
                    Proofs::Frame(bits) | Proofs::Operands(bits) => bits.words(),
                    Proofs::Pairs(_) => unreachable!(),
                });
                for (index, &word) in bits.words().iter().enumerate() {
                    let extra = word & !known.map_or(0, |words| words[index]);
                    for bit in word_members(index, extra) {
                        mark(bit % self.registers);
                    }
                }
            }
            Proofs::Pairs(rows) => {
                for (pc, row) in rows.iter().enumerate() {
                    for id in row.iter().flatten() {
                        let reg = usize::from(id.get() - 1);
                        if !proved.is_some_and(|p| p.holds(pc, reg)) {
                            mark(reg);
                        }
                    }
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
            && match &self.proofs {
                Proofs::Frame(bits) | Proofs::Operands(bits) => bits.contains(pc * self.registers + register),
                Proofs::Pairs(rows) => rows[pc].iter().flatten()
                    .any(|id| usize::from(id.get() - 1) == register),
            }
    }
}

fn write(bits: &mut BitSet, index: usize, slot: &Slot, first_visit: bool) {
    if proven(slot) {
        bits.insert(index);
    } else if !first_visit {
        bits.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::{Op, Operand};
    use crate::typed_ir::IntRange;
    use crate::vm::operations::binary_operator::Addition;

    #[test]
    fn frame_proofs_replace_only_the_visited_row_across_word_boundaries() {
        let instruction = WideInstruction::new(Op::Return, 1, 0, 0, 0);
        let mut frame = AbstractFrame::new(65, Slot::ANY);
        let mut facts = Int32Facts::new(3, frame.slots.len(), Demand::Frame);
        frame.slots[0] = Slot::of_type(Type::INT32);
        frame.slots[64] = Slot::of_ints(IntRange::NON_NEGATIVE);
        facts.record(1, &frame, instruction);
        facts.record(2, &frame, instruction);
        frame.slots[0] = Slot::ANY;
        frame.slots[1] = Slot::of_type(Type::INT32);
        frame.slots[64] = Slot::of_ints(IntRange::WORD);
        facts.record(1, &frame, instruction);
        assert!(!facts.reaches(0));
        for (register, slot) in frame.slots.iter().enumerate() {
            let expected = slot.ty != Type::NEVER && slot.ty.is_subtype(Type::INT32);
            assert_eq!(facts.holds(1, register), expected);
            assert_eq!(facts.holds(2, register), matches!(register, 0 | 64));
        }
    }

    #[test]
    fn operand_projection_overwrites_only_demanded_facts_across_visits() {
        let constant = Operand::constant(0).unwrap().0;
        let code = [
            WideInstruction::new(Op::Binary, 2, 64, 1, Addition),
            WideInstruction::new(Op::JumpBinaryFalse, 0, 2, constant, 0),
            WideInstruction::new(Op::Return, 1, 0, 0, 0),
        ];
        let mut frame = AbstractFrame::new(65, Slot::ANY);
        let mut facts = Int32Facts::new(code.len(), frame.slots.len(), Demand::Operands);
        frame.slots.fill(Slot::of_ints(IntRange { min: 1, max: 2 }));
        for (pc, instruction) in code.into_iter().enumerate() {
            facts.record(pc, &frame, instruction);
            assert!(facts.reaches(pc));
            for register in 0..frame.slots.len() {
                let demanded = matches!((pc, register), (0, 64 | 1) | (1, 2));
                assert_eq!(facts.holds(pc, register), demanded);
            }
        }
        frame.slots[64] = Slot::ANY;
        facts.record(0, &frame, code[0]);
        assert!(!facts.holds(0, 64));
        assert!(facts.holds(0, 1));
        assert!(facts.holds(1, 2));
    }
}
