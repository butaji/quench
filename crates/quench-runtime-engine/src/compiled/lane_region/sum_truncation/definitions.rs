//! The types the definitions of a region's instructions give their results.

use super::*;

impl Lowering<'_, '_> {
    /// The type each instruction's result takes where it defines one, by PC (`for_each_definition`).
    pub(super) fn definitions_at(
        &self,
        instructions: &[WideInstruction],
        leaders: &BitSet,
        written: &dyn Fn(WideInstruction) -> super::super::facts::Writes,
    ) -> Vec<Option<Type>> {
        let native_calls = self.analysis.native_calls;
        let mut defined: Vec<Option<Type>> = vec![None; instructions.len()];
        self.analysis.facts.for_each_definition(
            instructions,
            leaders,
            &self.inputs.program.constants,
            written,
            native_calls,
            0..=instructions.len().saturating_sub(1),
            |pc, register, ty| {
                if register == instructions[pc].result_register() {
                    defined[pc] = Some(ty);
                }
            },
        );
        defined
    }

    /// Whether the instruction at `pc` is one the caller's own frame runs, not an inlined callee's.
    pub(super) fn caller_origin(&self, pc: usize) -> bool {
        matches!(
            self.inputs.unit.origins.get(pc),
            Some(super::super::lane_unit::Origin::Caller(_))
        )
    }
}
