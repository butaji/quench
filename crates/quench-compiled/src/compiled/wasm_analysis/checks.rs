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

    /// The states of `block_count` basic-block leaders with entry at block 0, and the worklist of leader PCs.
    pub(super) fn seeded_states(
        block_count: usize,
        entry: AnalysisState,
    ) -> (Vec<Option<AnalysisState>>, Vec<usize>) {
        let mut states: Vec<Option<AnalysisState>> = vec![None; block_count];
        states[0] = Some(entry);
        (states, vec![0usize])
    }
}

pub(super) const NO_BLOCK: u32 = u32::MAX;

/// Maps basic-block leader PCs to dense block-state indices.
pub(super) struct BlockMap {
    pc_to_block: Vec<u32>,
    pub(super) starts: Vec<u32>,
}

impl BlockMap {
    pub(super) fn compute(
        function: &Function,
        instructions: &[WideInstruction],
        catches: &[(u32, wasm_catch::Catch)],
    ) -> Self {
        let leaders = mark_leaders(function, instructions, catches);
        assign_blocks(leaders)
    }

    pub(super) fn block_of(&self, pc: usize) -> usize {
        self.pc_to_block[pc] as usize
    }

    pub(super) fn continues_block(&self, pc: usize, succs: &[usize]) -> bool {
        succs.len() == 1
            && succs[0] == pc + 1
            && self.pc_to_block[pc + 1] == NO_BLOCK
    }

    pub(super) fn len(&self) -> usize {
        self.starts.len()
    }
}

fn mark_leaders(
    function: &Function,
    instructions: &[WideInstruction],
    catches: &[(u32, wasm_catch::Catch)],
) -> Vec<bool> {
    let len = instructions.len();
    let mut is_leader = vec![false; len];
    if len > 0 {
        is_leader[0] = true;
    }
    for (pc, &instruction) in instructions.iter().enumerate() {
        let succs = successors(function, pc, instruction);
        if succs.len() != 1 || succs[0] != pc + 1 {
            succs.into_iter().for_each(|s| is_leader[s] = true);
            if let Some(next) = is_leader.get_mut(pc + 1) {
                *next = true;
            }
        }
    }
    for &(_, catch) in catches {
        is_leader[catch.target] = true;
    }
    is_leader
}

fn assign_blocks(leaders: Vec<bool>) -> BlockMap {
    let mut pc_to_block = vec![NO_BLOCK; leaders.len()];
    let mut starts = Vec::new();
    for (pc, leader) in leaders.into_iter().enumerate() {
        if leader {
            pc_to_block[pc] = starts.len() as u32;
            starts.push(pc as u32);
        }
    }
    BlockMap { pc_to_block, starts }
}
