//! The checks of the Wasm table and segment steps in the u-jit's analysis: each operand must have
//! the kind the callout reads it as, and the table or segment it names must be bound.

use crate::compiled::wasm_instance_stage::value_kind;
use crate::compiled::{Analysis, AnalysisState, Kind, Slot};
use quench_runtime::bytecode::{Function, Register, WideInstruction};
use quench_runtime::staged::wasm_table_ops::TableOp;

/// A binding register's environment slot, which a callout can name.
fn binding_slot(state: &AnalysisState, register: Option<Register>, registers: u16) -> Option<u32> {
    match state.get(register?, registers)? {
        Slot::Binding(slot) if slot <= u32::from(u16::MAX) => Some(slot),
        _ => None,
    }
}

/// A table operand: a binding of a 32-bit table.
fn table_operand(
    analysis: &Analysis<'_>,
    state: &AnalysisState,
    register: Option<Register>,
    registers: u16,
) -> Option<()> {
    let slot = binding_slot(state, register, registers)?;
    analysis.binds_table32(slot).then_some(())
}

/// A word operand: an `I32` value.
fn word_operand(state: &AnalysisState, register: Option<Register>, registers: u16) -> Option<()> {
    (value_kind(state.get(register?, registers)?)? == Kind::I32).then_some(())
}

/// A reference operand: a `Reference` value.
fn reference_operand(state: &AnalysisState, register: Option<Register>, registers: u16) -> Option<()> {
    (value_kind(state.get(register?, registers)?)? == Kind::Reference).then_some(())
}

impl Analysis<'_> {
    /// Checks a table or segment step: its table is a 32-bit table binding and its segment a
    /// binding, its words are `I32`, its reference an `I64` word, and `memory.init`'s memory is
    /// the function's memory register, which the step reads (`Step::reads_memory`). A step is
    /// admitted only with callouts, which every operation makes.
    pub fn transfer_table(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        op: TableOp,
        memory: (Option<Register>, Option<u32>),
    ) -> Option<()> {
        self.callouts.then_some(())?;
        let registers = function.registers;
        let (_, memory_slot) = memory;
        let (first, second) = op.bindings(instruction);
        let (first, second) = (first.map(Register::from_raw), second.map(Register::from_raw));
        let words = op.words(instruction).map(|word| word.map(Register::from_raw));
        match op {
            TableOp::SegmentDrop => Some(()),
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit => self.transfer_segment_op(
                state,
                (instruction, op),
                (first, second, words),
                (registers, memory_slot),
            ),
            _ => self.transfer_element_op(state, (instruction, op), first, words, registers),
        }
    }

    /// Checks the element operations: a table, then the words and the reference each one reads
    /// and the result it writes.
    fn transfer_element_op(
        &self,
        state: &mut AnalysisState,
        (instruction, op): (WideInstruction, TableOp),
        first: Option<Register>,
        words: [Option<Register>; 3],
        registers: u16,
    ) -> Option<()> {
        table_operand(self, state, first, registers)?;
        match op {
            TableOp::Size => state.set(instruction.register_a(), registers, Slot::Value(Kind::I32)),
            TableOp::Get => {
                word_operand(state, words[0], registers)?;
                state.set(instruction.register_a(), registers, Slot::Value(Kind::Reference))
            }
            TableOp::Set => {
                word_operand(state, words[0], registers)?;
                reference_operand(state, op.value(instruction).map(Register::from_raw), registers)
            }
            TableOp::Grow => {
                word_operand(state, words[0], registers)?;
                reference_operand(state, op.value(instruction).map(Register::from_raw), registers)?;
                state.set(instruction.register_a(), registers, Slot::Value(Kind::I32))
            }
            TableOp::Fill => {
                reference_operand(state, op.value(instruction).map(Register::from_raw), registers)?;
                word_operand(state, words[0], registers)?;
                word_operand(state, words[1], registers)
            }
            TableOp::Copy | TableOp::Init | TableOp::MemoryInit | TableOp::SegmentDrop => {
                unreachable!("segment operations are checked by `transfer_segment_op`")
            }
        }
    }

    /// Checks the segment and table-to-table operations: their tables or bindings, and their
    /// words; `memory.init` also reads its memory register.
    fn transfer_segment_op(
        &self,
        state: &mut AnalysisState,
        (instruction, op): (WideInstruction, TableOp),
        (first, second, words): (Option<Register>, Option<Register>, [Option<Register>; 3]),
        (registers, memory_slot): (u16, Option<u32>),
    ) -> Option<()> {
        match op {
            TableOp::Copy => {
                table_operand(self, state, first, registers)?;
                table_operand(self, state, second, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            TableOp::Init => {
                table_operand(self, state, first, registers)?;
                binding_slot(state, second, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            TableOp::MemoryInit => {
                (state.get(instruction.register_a(), registers) == Some(Slot::Memory)).then_some(())?;
                memory_slot?;
                binding_slot(state, first, registers)?;
                words
                    .into_iter()
                    .try_for_each(|register| word_operand(state, register, registers))
            }
            _ => unreachable!("only segment operations are checked by `transfer_segment_op`"),
        }
    }
}
