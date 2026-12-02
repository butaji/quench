use super::*;

impl Lowering<'_, '_> {
    /// The accumulators that entered as a Number (an int32 or a double) and that every definition keeps a Number are
    /// carried as a double, as C carries its `double` sum: the entering edge proves it once, and the loop neither
    /// boxes nor tests it.
    pub(in super::super) fn number_candidates(
        &self,
        initial: &[Type],
        instructions: &[WideInstruction],
        boundaries: &BitSet,
        (header, back): (usize, usize),
    ) -> BitSet {
        let mut numbers: BitSet = BitSet::with_capacity(initial.len());
        self.analysis.facts.for_each_definition(
            instructions,
            boundaries,
            &self.inputs.program.constants,
            &writes,
            self.analysis.native_calls,
            header..=back,
            |pc, register, _| {
                let index = usize::from(register);
                let entered = self
                    .inputs
                    .int_entries
                    .iter()
                    .any(|(entry, _)| *entry == register)
                    || self.inputs.number_entries.contains(&register);
                if (header..=back).contains(&pc)
                    && register < self.inputs.unit.caller_registers
                    && entered
                    && self.is_live(header, register)
                    && self.flow.written.contains(index)
                    && initial[index] == Type::ANY
                {
                    numbers.insert(index);
                }
            },
        );
        numbers
    }
}

/// The operator of an instruction an int32 operand can decide: a compare-and-jump's, or a numeric
/// binary's (`None` for any other).
// HAND-WRITTEN [Meaning NumericBinary; Operation CompareJump; dispatches per opcode or row]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn int32_operator(instruction: WideInstruction) -> Option<u32> {
    match () {
        _ if matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::CompareJump { .. })
        ) =>
        {
            Some(instruction.binary_operator_field())
        }
        _ if quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::NumericBinary,
        ) =>
        {
            Some(instruction.binary_operator())
        }
        _ => None,
    }
}
