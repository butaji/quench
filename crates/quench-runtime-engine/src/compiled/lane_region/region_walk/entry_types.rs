use super::*;

impl Lowering<'_, '_> {
    /// The types the entry's registers take before the walk: what the function's parameters, declarations and closed-world
    /// facts require of them, and the function's declared types the entry checks (`lower`).
    pub(in super::super) fn seed_entry_types(
        &mut self,
        request: &RegionSpecializer<'_>,
        prepared: &Prepared<'_>,
    ) -> Vec<Type> {
        let RegionPlan {
            coverage,
            completion,
            ..
        } = request.plan;
        let (program, function) = (self.inputs.program, prepared.function);
        self.mark_written(&prepared.instructions, prepared.count);
        let mut initial = completion.initial_types(prepared.count, usize::from(function.params));
        if let Coverage::Loop {
            header, backedge, ..
        } = coverage
        {
            seed_constant_entries(
                &prepared.instructions,
                program,
                (header, backedge),
                &mut initial,
            );
        }
        let heap = literals::heap_primitive_pcs(
            prepared.entry_pc,
            &initial,
            &prepared.instructions,
            &prepared.leaders,
            &program.constants,
            self.analysis.native_calls,
            &self.analysis.raises,
        );
        if !completion.numeric() {
            self.seed_declared_types(function, &heap, &mut initial);
        }
        initial
    }
}
