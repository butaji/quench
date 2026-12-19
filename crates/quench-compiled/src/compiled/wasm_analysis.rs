//! Wasm analysis: constants, bindings, signatures and the plan of each function.

use super::*;

#[path = "wasm_analysis/checks.rs"]
mod checks;

#[path = "wasm_analysis/facts.rs"]
mod facts;

#[path = "wasm_analysis/transfer.rs"]
mod transfer;
use transfer::Transfer;

impl Analysis<'_> {
    fn reject(&self, index: usize, reason: impl FnOnce() -> String) {
        let Some(rejections) = self.compile_rejections else {
            return;
        };
        let mut rejections = rejections.borrow_mut();
        if let Some(rejection) = rejections.get_mut(index)
            && rejection.is_none()
        {
            let reason = reason();
            *rejection = Some(reason.clone());
            eprintln!("QUENCH_WASM_JIT_REJECTION {index} {reason}");
        }
    }

    pub(super) fn constant(&self, index: usize) -> Option<Value> {
        self.vm.programs.constant(self.program, index)
    }

    /// The machine kind of a constant: `ref.null`'s null as a reference (`Kind::Reference`, its
    /// Value bits), i32-encoded scalars, boxed 64-bit scalars, and any other constant (the void
    /// result) as an inert i32.
    pub(super) fn constant_kind(&self, value: Value) -> Kind {
        if value.is_null() {
            return Kind::Reference;
        }
        match self.vm.decode_bits64(value) {
            Some(_) => Kind::I64,
            None => Kind::I32,
        }
    }

    /// The slot a constant defines: a vector's, or its machine kind's (`constant_kind`).
    pub(super) fn constant_slot(&self, value: Value) -> Slot {
        if self.vm.heap_reads().v128(value).is_some() {
            Slot::Vector
        } else {
            Slot::Value(self.constant_kind(value))
        }
    }

    /// A vector constant's bits.
    pub(super) fn constant_vector(&self, value: Value) -> Option<u128> {
        self.vm.heap_reads().v128(value).map(u128::from_le_bytes)
    }

    /// Check `register` names the function's memory for a vector access: the memory
    /// register, or a register an instance binding loaded the same direct memory into
    /// (lowering binds the memory afresh for each such access), which then is the
    /// function's compiled memory (`memory_slot`).
    pub(super) fn vector_memory(
        &self,
        function: &Function,
        state: &AnalysisState,
        register: Register,
        memory_register: Option<Register>,
        memory_slot: &mut Option<u32>,
    ) -> Option<()> {
        match state.get(register, function.registers)? {
            Slot::Memory if Some(register) == memory_register => {}
            Slot::Binding(slot)
                if self.binds_direct_memory(slot)
                    && memory_slot.is_none_or(|known| known == slot) =>
            {
                *memory_slot = Some(slot);
            }
            _ => return None,
        }
        memory_slot
            .is_some_and(|slot| self.supports_compiled_memory(slot))
            .then_some(())
    }

    /// The byte offset a vector access adds to its address (`WasmMemoryAddress`).
    pub(super) fn memory_offset(&self, index: usize) -> Option<u64> {
        let offset = self.vm.decode_bits64(self.constant(index)?)?;
        u32::try_from(offset).ok().map(u64::from)
    }

    /// A shuffle's lane selectors: sixteen byte indices into its two operands.
    pub(super) fn shuffle_lanes(
        &self,
        index: usize,
    ) -> Option<[u8; quench_runtime::wasm::V128_BYTES]> {
        self.vm.heap_reads().v128(self.constant(index)?)
    }

    pub(super) fn constant_bits(&self, value: Value) -> i64 {
        if value.is_null() {
            return value.to_bits() as i64;
        }
        match self.vm.decode_bits64(value) {
            Some(bits) => bits as i64,
            None => i64::from(value.wasm_bits32() as i32),
        }
    }

    /// What environment slot `slot` binds: the module's declared type where the plan has no instance
    /// (`declared`, an image's), else the instance's cell.
    fn binding(&self, slot: u32) -> quench_runtime::WasmBindingType {
        use quench_runtime::WasmBindingType as Binding;
        if let Some(declared) = self.declared {
            return declared
                .get(slot as usize)
                .copied()
                .unwrap_or(Binding::Other);
        }
        let heap = self.vm.heap_reads();
        match heap
            .environment_slot(self.env, slot as usize)
            .and_then(|binding| heap.get(binding))
        {
            Some(Cell::WasmGlobal { ty, .. }) => Binding::Global(*ty),
            Some(Cell::WasmMemory { bytes, header, .. }) => Binding::Memory {
                ty: header.ty,
                direct: bytes.is_direct(),
            },
            Some(Cell::WasmTable { table64, .. }) => Binding::Table { table64: *table64 },
            _ => Binding::Other,
        }
    }

    /// The type of the global bound at environment slot `slot`.
    pub(super) fn global_type(&self, slot: u32) -> Option<quench_runtime::WasmType> {
        match self.binding(slot) {
            quench_runtime::WasmBindingType::Global(ty) => Some(ty),
            _ => None,
        }
    }

    /// Whether `slot` binds a memory compiled code can view (`MemoryStorage::is_direct`).
    pub(super) fn binds_direct_memory(&self, slot: u32) -> bool {
        matches!(
            self.binding(slot),
            quench_runtime::WasmBindingType::Memory { direct: true, .. }
        )
    }

    /// Whether a bound memory has the representation supported by native
    /// linear-memory operations: direct memory32 with ordinary Wasm pages.
    pub(super) fn supports_compiled_memory(&self, slot: u32) -> bool {
        matches!(self.binding(slot), quench_runtime::WasmBindingType::Memory { ty, direct: true }
            if !ty.memory64 && ty.page_size() as usize == (1usize << quench_runtime::wasm::memory::WASM_PAGE_BITS))
    }

    pub(super) fn binds_table32(&self, slot: u32) -> bool {
        matches!(
            self.binding(slot),
            quench_runtime::WasmBindingType::Table { table64: false }
        )
    }

    pub(super) fn signature(&self, index: u32) -> Option<&quench_runtime::WasmSignature> {
        self.vm
            .programs
            .wasm_function_signature(self.program, index)
    }

    /// The signature of `function` when it is imported.
    pub(super) fn import_signature(&self, function: u32) -> Option<&quench_runtime::WasmSignature> {
        let signatures = self.vm.programs.wasm_signatures(self.program)?;
        signatures
            .defined_index(function)
            .is_none()
            .then(|| signatures.get(function as usize))?
    }

    pub(super) fn type_signature(&self, index: u32) -> Option<&quench_runtime::WasmSignature> {
        self.vm
            .programs
            .wasm_signatures(self.program)?
            .type_signature(index)
    }

    /// The function's plan, assuming every function in `callable` compiles.
    pub(super) fn plan(
        &self,
        index: usize,
        callable: &quench_runtime::bitset::BitSet,
        memory_slot: &mut Option<u32>,
    ) -> Option<Plan> {
        let timing = self
            .compile_rejections
            .as_ref()
            .map(|_| (quench_runtime::clock::host_instant(), jit_memory_snapshot()));
        let function = &self.code.function(index);
        let (params, result, parameter_base) = self.checked_signature(index, function)?;
        let memory_register = crate::compiled::lane_words::memory_register(function);
        let instructions = Self::widened_instructions(function);
        let entry = Self::entry_state(function, &params, parameter_base)?;
        let (mut states, blocks, catches, bound) = self.settle_states(
            index,
            function,
            &instructions,
            callable,
            (memory_register, &mut *memory_slot),
            result,
            entry,
        )?;
        Self::report_plan(index, timing, &instructions, function, &states);
        let facts = self.build_plan_facts(
            &mut states,
            &blocks,
            &instructions,
            function,
            callable,
            (memory_register, *memory_slot),
            result,
            bound,
        );
        let plan = Plan {
            params,
            result,
            operands: facts.operands,
            seconds: facts.seconds,
            references: facts.references,
            gc_reads: facts.gc_reads,
            registers: function.registers,
            catches,
        };
        Some(plan)
    }

    /// Reports the cost of planning function `index` when planning was timed (`plan_report`).
    fn report_plan(
        index: usize,
        timing: Option<(std::time::Instant, Option<(u64, u64)>)>,
        instructions: &[WideInstruction],
        function: &Function,
        states: &[Option<AnalysisState>],
    ) {
        if let Some((started, memory_before)) = timing {
            plan_report::report(
                index,
                started,
                memory_before,
                instructions.len(),
                usize::from(function.registers),
                states,
            );
        }
    }

    /// The function's instructions, widened, in order.
    fn widened_instructions(function: &Function) -> Vec<WideInstruction> {
        function
            .code
            .iter()
            .map(|packed| function.widened(*packed))
            .collect()
    }
    /// The signature a plan admits for function `index`, with its parameter register base; a
    /// function outside it is rejected with its reason.
    fn checked_signature(
        &self,
        index: usize,
        function: &Function,
    ) -> Option<(
        Vec<quench_runtime::WasmType>,
        Option<quench_runtime::WasmType>,
        usize,
    )> {
        let Some(signature) = self.signature(index as u32) else {
            self.reject(index, || "missing-signature".into());
            return None;
        };
        if function.locals != 0 && self.code.kind != quench_runtime::bytecode::ProgramKind::Wasm {
            self.reject(index, || format!("frame-locals:{}", function.locals));
            return None;
        }
        if signature.results.len() > 1 {
            self.reject(index, || {
                format!("multi-value-results:{}", signature.results.len())
            });
            return None;
        }
        let params = signature.params.clone();
        let result = signature.results.first().copied();
        self.checked_kinds(index, &params, result)?;
        let Some(parameter_base) = function.parameter_registers.map(|base| base.index()) else {
            self.reject(index, || "missing-parameter-register-base".into());
            return None;
        };
        if parameter_base + params.len() > usize::from(function.registers) {
            self.reject(index, || "parameters-outside-register-window".into());
            return None;
        }
        Some((params, result, parameter_base))
    }

    /// The state at entry: each parameter's kind in its register.
    fn entry_state(
        function: &Function,
        params: &[quench_runtime::WasmType],
        parameter_base: usize,
    ) -> Option<AnalysisState> {
        let mut entry = AnalysisState::new();
        for (offset, ty) in params.iter().enumerate() {
            entry.set(
                Register::from_raw(u16::try_from(parameter_base + offset).ok()?),
                function.registers,
                Slot::Value(Kind::of(*ty)?),
            )?;
        }
        Some(entry)
    }

    /// The basic-block leader states once the worklist settles from `entry`, with the block map
    /// and the function's sparse catch frame; `None` where the function is rejected.
    fn settle_states(
        &self,
        index: usize,
        function: &Function,
        instructions: &[WideInstruction],
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<Register>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
        entry: AnalysisState,
    ) -> Option<(
        Vec<Option<AnalysisState>>,
        checks::BlockMap,
        Box<[(u32, wasm_catch::Catch)]>,
        u16,
    )> {
        let (catches, bound) = wasm_catch::catch_frame(function)?;
        let blocks = checks::BlockMap::compute(function, instructions, &catches);
        let (mut states, mut work) = Self::seeded_states(blocks.len(), entry);
        while let Some(start_pc) = work.pop() {
            let mut state = states[blocks.block_of(start_pc)]
                .clone()
                .expect("queued block leaders have a state");
            self.settle_block(
                index,
                function,
                instructions,
                &blocks,
                &catches,
                bound,
                start_pc,
                &mut state,
                callable,
                (memory.0, &mut *memory.1),
                result,
                &mut states,
                &mut work,
            )?;
        }
        Some((states, blocks, catches, bound))
    }

    #[allow(clippy::too_many_arguments)]
    fn settle_block(
        &self,
        index: usize,
        function: &Function,
        instructions: &[WideInstruction],
        blocks: &checks::BlockMap,
        catches: &[(u32, wasm_catch::Catch)],
        bound: u16,
        start_pc: usize,
        state: &mut AnalysisState,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<Register>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
        states: &mut [Option<AnalysisState>],
        work: &mut Vec<usize>,
    ) -> Option<()> {
        let mut pc = start_pc;
        loop {
            let instruction = instructions[pc];
            self.check_callee(index, pc, instruction, callable)?;
            if let Some(&catch) = wasm_plan::sparse_find(catches, pc) {
                let target_slot = &mut states[blocks.block_of(catch.target)];
                wasm_catch::raise_edge(target_slot, work, catch, state, bound)?;
            }
            if self
                .transfer(function, pc, instruction, state, callable, (memory.0, &mut *memory.1), result)
                .is_none()
            {
                let op = instruction.op();
                self.reject(index, || format!("unsupported-instruction:{op:?}@{pc}"));
                return None;
            }
            let succs = successors(function, pc, instruction);
            if blocks.continues_block(pc, &succs) {
                pc += 1;
                continue;
            }
            return self.join_block_successors(blocks, &succs, state, states, work);
        }
    }

    /// Rejects the function where the instruction at `pc` calls a callee it does not compile.
    fn check_callee(
        &self,
        index: usize,
        pc: usize,
        instruction: WideInstruction,
        callable: &quench_runtime::bitset::BitSet,
    ) -> Option<()> {
        if let Some(callee) =
            Step::of(instruction.op(), instruction.imm()).and_then(|step| step.callee(instruction))
            && !callable.contains(callee)
            && !self.experimental_root_compilation
        {
            self.reject(index, || format!("uncompiled-callee:{callee}@{pc}"));
            return None;
        }
        Some(())
    }

    /// Joins `state` into each successor leader block, queueing those it changes.
    fn join_block_successors(
        &self,
        blocks: &checks::BlockMap,
        succs: &[usize],
        state: &AnalysisState,
        states: &mut [Option<AnalysisState>],
        work: &mut Vec<usize>,
    ) -> Option<()> {
        for &successor in succs {
            let changed = match &mut states[blocks.block_of(successor)] {
                Some(existing) => existing.join_from(state),
                target @ None => {
                    *target = Some(state.clone());
                    true
                }
            };
            if changed {
                work.push(successor);
            }
        }
        Some(())
    }

    /// Check `instruction` has a compiled denotation in `state`, and apply its
    /// register writes. `memory` is the function's memory register and the slot it binds.
    fn transfer(
        &self,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<Register>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
    ) -> Option<()> {
        let step = Step::of(instruction.op(), instruction.imm())?;
        wasm_step_admitted(function, instruction, step, memory.0)?;
        let mut tier = Transfer {
            analysis: self,
            function,
            state,
            callable,
            memory,
            result,
        };
        quench_runtime::staged::wasm_step::dispatch(&mut tier, pc, instruction, step)
    }
}
