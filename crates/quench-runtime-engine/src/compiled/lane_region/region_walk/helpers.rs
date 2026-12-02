use super::*;

impl Lowering<'_, '_> {
    /// The region's facts from its entry types at each leader (`facts::analyze`).
    pub(super) fn analyze_facts(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        initial: &Vec<Type>,
    ) {
        let RegionSpecializer {
            fields,
            global_reads,
            ..
        } = *request;
        let own_shape =
            |pc: usize| own_field_shape(&prepared.instructions, global_reads, fields, pc);
        self.analysis.facts = super::super::facts::analyze(
            prepared.entry_pc,
            initial,
            &prepared.instructions,
            &prepared.leaders,
            &self.inputs.program.constants,
            &writes,
            &own_shape,
            self.analysis.native_calls,
            &self.analysis.raises,
            super::super::facts::Seeds::observing(self.inputs.observed),
        );
    }

    /// The arrays that the loops index, from a preliminary run of the facts without their captured reads (`loop_arrays`
    /// before the hoists): a typed or double view's store the run proves a Number store changes no length, so it does not
    /// keep a loop's `length` from its entry (`invariant_reads`).
    pub(super) fn note_loop_arrays(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
        loops: &[(usize, usize)],
    ) {
        let (unit, coverage) = (self.inputs.unit, self.analysis.coverage);
        self.loops.loop_arrays = loop_arrays::loop_arrays(
            unit,
            loops,
            &prepared.leaders,
            |_, _| false,
            |at| self.held_field(at),
            self.analysis.views,
            request.typed_kinds,
            request.typed_captures,
            &self.hoists.intrinsics,
            |pc| coverage.lowered(pc),
        );
    }

    /// Orders each header's hoisted reads, so that callee reads and bindings precede their inlined captures.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
    // Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
    pub(super) fn order_hoisted_reads(&mut self, instructions: &[WideInstruction]) {
        let unit = self.inputs.unit;
        // Field admissions establish the actual counterpart types used to select
        // capture views. Callee reads/bindings must precede their inlined captures.
        for reads in self.hoists.hoists.values_mut() {
            reads.sort_by_key(|read| {
                (
                    matches!(
                        crate::compiled::performed(&instructions[read.pc]),
                        Some(quench_runtime::staged::Operation::LoadCapture { .. })
                    ),
                    matches!(
                        unit.origins[read.pc],
                        super::super::lane_unit::Origin::Inlined { .. }
                    ),
                )
            });
        }
    }
}
