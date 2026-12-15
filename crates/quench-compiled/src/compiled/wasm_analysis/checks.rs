use super::*;

impl Analysis<'_> {
    /// Rejects a signature with a parameter or result type no kind holds.
    pub(super) fn checked_kinds(
        &self,
        index: usize,
        params: &[quench_runtime::WasmType],
        result: Option<quench_runtime::WasmType>,
    ) -> Option<()> {
        if let Some(ty) = params
            .iter()
            .chain(result.iter())
            .find(|ty| Kind::of(**ty).is_none())
        {
            self.reject(index, || format!("unsupported-signature-type:{ty:?}"));
            return None;
        }
        Some(())
    }

    pub(super) fn transfer_and_join(
        &self,
        index: usize,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<Register>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
        states: &mut [Option<AnalysisState>],
        work: &mut Vec<usize>,
    ) -> Option<()> {
        if self
            .transfer(
                function,
                pc,
                instruction,
                state,
                callable,
                (memory.0, &mut *memory.1),
                result,
            )
            .is_none()
        {
            let op = instruction.op();
            self.reject(index, || format!("unsupported-instruction:{op:?}@{pc}"));
            return None;
        }
        self.join_successors(index, function, pc, instruction, state, states, work)?;
        Some(())
    }

    /// The states of a `len`-instruction body with its entry state at pc 0, and the worklist holding that entry.
    pub(super) fn seeded_states(
        len: usize,
        entry: AnalysisState,
    ) -> (Vec<Option<AnalysisState>>, Vec<usize>) {
        let mut states: Vec<Option<AnalysisState>> = vec![None; len];
        states[0] = Some(entry);
        (states, vec![0usize])
    }
}
