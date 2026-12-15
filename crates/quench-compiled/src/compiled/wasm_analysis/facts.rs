//! Per-instruction facts of a settled plan: operands, second bindings, references and the
//! kinds of allocating reads (`Plan`).

use super::*;

impl Analysis<'_> {
    /// Per instruction, the operand fact of its reachable state (`Plan::operands`).
    pub(super) fn operand_facts(
        states: &[Option<AnalysisState>],
        instructions: &[WideInstruction],
        function: &Function,
        bound: u16,
    ) -> Vec<Option<Slot>> {
        states
            .iter()
            .zip(instructions)
            .map(|(state, instruction)| {
                let state = state.as_ref()?;
                let operand = Step::of(instruction.op(), instruction.imm()).map_or_else(
                    || Register::from_raw(instruction.b()),
                    |step| Register::from_raw(step.operand(*instruction, function.registers)),
                );
                Some(state.get(operand, bound).unwrap_or(Slot::Conflict))
            })
            .collect()
    }

    /// Per instruction, the second binding fact of a table copy or segment init (`Plan::seconds`).
    pub(super) fn second_binding_facts(
        states: &[Option<AnalysisState>],
        instructions: &[WideInstruction],
        function: &Function,
    ) -> Vec<Option<Slot>> {
        states
            .iter()
            .zip(instructions)
            .map(|(state, instruction)| {
                let state = state.as_ref()?;
                let register =
                    Register::from_raw(Step::of(instruction.op(), instruction.imm())?.second_binding(*instruction)?);
                state.get(register, function.registers)
            })
            .collect()
    }

    /// Per instruction, the registers its state holds as references (`Plan::references`).
    pub(super) fn reference_registers(states: &[Option<AnalysisState>]) -> Vec<Vec<Register>> {
        states
            .iter()
            .map(|state| {
                state.as_ref().map_or_else(Vec::new, |state| {
                    state
                        .slots
                        .iter()
                        .filter(|(_, slot)| *slot == Slot::Value(Kind::Reference))
                        .map(|(register, _)| *register)
                        .collect()
                })
            })
            .collect()
    }

    /// Per instruction, the kinds of the registers its allocating reads take (`Plan::gc_reads`).
    pub(super) fn gc_read_kinds(
        states: &[Option<AnalysisState>],
        instructions: &[WideInstruction],
        function: &Function,
    ) -> Vec<Vec<(Register, Kind)>> {
        states
            .iter()
            .zip(instructions)
            .map(|(state, instruction)| {
                let (Some(state), Some(reads)) = (
                    state.as_ref(),
                    allocating_reads(*instruction)
                        .or_else(|| wasm_exception_stage::reads(*instruction)),
                ) else {
                    return Vec::new();
                };
                // Every operand is checked as a value at analysis, so none is dropped here.
                reads
                    .into_iter()
                    .map(|register| match state.get(register, function.registers)? {
                        Slot::Value(kind) => Some((register, kind)),
                        Slot::Memory32Address => Some((register, Kind::I64)),
                        _ => None,
                    })
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_default()
            })
            .collect()
    }
}
