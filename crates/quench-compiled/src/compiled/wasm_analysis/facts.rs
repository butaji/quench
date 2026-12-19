//! Per-instruction facts of a settled plan: operands, second bindings, references and the
//! kinds of allocating reads (`Plan`).

use super::*;

pub(super) struct PlanFacts {
    pub(super) operands: Vec<Option<Slot>>,
    pub(super) seconds: Box<[(u32, Slot)]>,
    pub(super) references: Box<[(u32, Box<[Register]>)]>,
    pub(super) gc_reads: Box<[(u32, Box<[(Register, Kind)]>)]>,
}

struct FactBuilder {
    operands: Vec<Option<Slot>>,
    seconds: Vec<(u32, Slot)>,
    references: Vec<(u32, Box<[Register]>)>,
    gc_reads: Vec<(u32, Box<[(Register, Kind)]>)>,
}

impl FactBuilder {
    fn new(len: usize) -> Self {
        Self {
            operands: vec![None; len],
            seconds: Vec::new(),
            references: Vec::new(),
            gc_reads: Vec::new(),
        }
    }

    fn record(
        &mut self,
        pc: usize,
        state: &AnalysisState,
        instruction: WideInstruction,
        function: &Function,
        bound: u16,
    ) {
        let operand = Step::of(instruction.op(), instruction.imm()).map_or_else(
            || Register::from_raw(instruction.b()),
            |step| step.operand(instruction, function.registers),
        );
        self.operands[pc] = Some(state.get(operand, bound).unwrap_or(Slot::Conflict));
        let pc_u32 = pc as u32;
        if let Some(second) = Step::of(instruction.op(), instruction.imm())
            .and_then(|step| step.second_binding(instruction))
            .and_then(|register| state.get(register, function.registers))
        {
            self.seconds.push((pc_u32, second));
        }
        let refs: Vec<Register> = state
            .slots
            .iter()
            .filter(|(_, slot)| *slot == Slot::Value(Kind::Reference))
            .map(|(register, _)| *register)
            .collect();
        if !refs.is_empty() {
            self.references.push((pc_u32, refs.into_boxed_slice()));
        }
        let reads = allocating_reads(instruction).or_else(|| wasm_exception_stage::reads(instruction));
        if let Some(reads) = reads.and_then(|list| collect_gc_reads(list, state, function.registers))
            && !reads.is_empty()
        {
            self.gc_reads.push((pc_u32, reads));
        }
    }

    fn finish(self) -> PlanFacts {
        PlanFacts {
            operands: self.operands,
            seconds: self.seconds.into_boxed_slice(),
            references: self.references.into_boxed_slice(),
            gc_reads: self.gc_reads.into_boxed_slice(),
        }
    }
}

fn collect_gc_reads(
    reads: Vec<Register>,
    state: &AnalysisState,
    registers: u16,
) -> Option<Box<[(Register, Kind)]>> {
    reads
        .into_iter()
        .map(|register| match state.get(register, registers)? {
            Slot::Value(kind) => Some((register, kind)),
            Slot::Memory32Address => Some((register, Kind::I64)),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()
        .map(Vec::into_boxed_slice)
}

impl Analysis<'_> {
    /// Replays each reachable basic block once from its settled leader state to derive sparse facts.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_plan_facts(
        &self,
        block_states: &mut [Option<AnalysisState>],
        blocks: &checks::BlockMap,
        instructions: &[WideInstruction],
        function: &Function,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<Register>, Option<u32>),
        result: Option<quench_runtime::WasmType>,
        bound: u16,
    ) -> PlanFacts {
        let mut builder = FactBuilder::new(instructions.len());
        let mut replay_mem = memory.1;
        for (block_id, &start_pc) in blocks.starts.iter().enumerate() {
            let Some(mut state) = block_states[block_id].take() else {
                continue;
            };
            let mut pc = start_pc as usize;
            loop {
                let instruction = instructions[pc];
                builder.record(pc, &state, instruction, function, bound);
                let succs = successors(function, pc, instruction);
                if !blocks.continues_block(pc, &succs) {
                    break;
                }
                let _ = self.transfer(
                    function,
                    pc,
                    instruction,
                    &mut state,
                    callable,
                    (memory.0, &mut replay_mem),
                    result,
                );
                pc += 1;
            }
        }
        builder.finish()
    }
}
