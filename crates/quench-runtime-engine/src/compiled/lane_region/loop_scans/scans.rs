use super::*;

impl<'a> LoopScan<'a> {
    /// The scan of the loop at `header` over `body`: `quiet_store` proves a store through a typed view changes no length.
    pub(in super::super) fn of(
        (program, unit, global_reads): (
            &'a ResidualProgram,
            &'a super::super::lane_unit::Unit,
            &'a quench_runtime::vm::global_facts::GlobalReads,
        ),
        header: usize,
        body: &[WideInstruction],
        (intrinsics, quiet_store): (&native_calls::Intrinsics, &dyn Fn(usize) -> bool),
        boundaries: &'a BitSet,
    ) -> Self {
        let written = body
            .iter()
            .flat_map(|candidate| writes(*candidate))
            .collect();
        let stored = body
            .iter()
            .filter(|candidate| stores_own(**candidate))
            .map(|candidate| candidate.atom_index())
            .collect();
        // An element store, an append or a pop may change its array's `length`; a store
        // `quiet_store` proves through a typed view changes none.
        let resizes = body.iter().enumerate().any(|(offset, candidate)| {
            let pc = header + offset;
            (stores_element(*candidate) && !quiet_store(pc))
                || native_calls::resizes(intrinsics, pc)
        });
        Self {
            program,
            unit,
            global_reads,
            header,
            boundaries,
            written,
            stored,
            resizes,
        }
    }
}
