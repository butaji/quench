//! Wasm analysis: constants, bindings, signatures and the plan of each function.

use super::*;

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
        register: u16,
        memory_register: Option<u16>,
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
        let plan_started = self
            .compile_rejections
            .as_ref()
            .map(|_| std::time::Instant::now());
        let memory_before = plan_started.and_then(|_| jit_memory_snapshot());
        let function = &self.code.function(index);
        let (params, result, parameter_base) = self.checked_signature(index, function)?;
        let memory_register = crate::dispatch_fast::memory_register(function);
        let instructions = Self::widened_instructions(function);
        let entry = Self::entry_state(function, &params, parameter_base)?;
        let (states, catches, bound) = self.settle_states(
            index,
            function,
            &instructions,
            callable,
            (memory_register, memory_slot),
            result,
            entry,
        )?;
        let operands = Self::operand_facts(&states, &instructions, function, bound);
        let seconds = Self::second_binding_facts(&states, &instructions, function);
        let references = Self::reference_registers(&states);
        let gc_reads = Self::gc_read_kinds(&states, &instructions, function);
        if let Some(started) = plan_started {
            plan_report::report(
                index,
                started,
                memory_before,
                instructions.len(),
                usize::from(function.registers),
                &states,
            );
        }
        Some(Plan {
            params,
            result,
            operands,
            seconds,
            references,
            gc_reads,
            registers: function.registers,
            catches,
        })
    }

    /// The function's instructions, widened, in order.
    fn widened_instructions(function: &Function) -> Vec<WideInstruction> {
        function
            .code
            .iter()
            .map(|packed| function.widened(*packed))
            .collect()
    }

    /// Rejects a signature with a parameter or result type no kind holds.
    fn checked_kinds(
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
        let Some(parameter_base) = function.parameter_registers.map(usize::from) else {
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
                u16::try_from(parameter_base + offset).ok()?,
                function.registers,
                Slot::Value(Kind::of(*ty)?),
            )?;
        }
        Some(entry)
    }

    /// The register state at each instruction once the worklist settles from `entry`, with the
    /// function's catch frame; `None` where the function is rejected.
    fn settle_states(
        &self,
        index: usize,
        function: &Function,
        instructions: &[WideInstruction],
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<u16>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
        entry: AnalysisState,
    ) -> Option<(
        Vec<Option<AnalysisState>>,
        Vec<Option<wasm_catch::Catch>>,
        u16,
    )> {
        let (mut states, mut work) = Self::seeded_states(instructions.len(), entry);
        let (catches, bound) = wasm_catch::catch_frame(function)?;
        while let Some(pc) = work.pop() {
            let instruction = instructions[pc];
            let mut state = states[pc]
                .clone()
                .expect("queued instructions have a state");
            self.check_callee(index, pc, instruction, callable)?;
            wasm_catch::raise_edge(&mut states, &mut work, catches[pc], &state, bound)?;
            self.transfer_and_join(
                index,
                function,
                pc,
                instruction,
                &mut state,
                callable,
                (memory.0, &mut *memory.1),
                result,
                &mut states,
                &mut work,
            )?;
        }
        Some((states, catches, bound))
    }

    fn transfer_and_join(
        &self,
        index: usize,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<u16>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
        states: &mut Vec<Option<AnalysisState>>,
        work: &mut Vec<usize>,
    ) -> Option<()> {
        if self
            .transfer(
                function,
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
    fn seeded_states(len: usize, entry: AnalysisState) -> (Vec<Option<AnalysisState>>, Vec<usize>) {
        let mut states: Vec<Option<AnalysisState>> = vec![None; len];
        states[0] = Some(entry);
        (states, vec![0usize])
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

    /// Joins `state` into each successor of the instruction at `pc`, queueing those it changes;
    /// a successor out of range rejects the function.
    fn join_successors(
        &self,
        index: usize,
        function: &Function,
        pc: usize,
        instruction: WideInstruction,
        state: &AnalysisState,
        states: &mut [Option<AnalysisState>],
        work: &mut Vec<usize>,
    ) -> Option<()> {
        for successor in successors(function, pc, instruction) {
            if successor >= states.len() {
                self.reject(index, || format!("invalid-successor:{successor}@{pc}"));
                return None;
            }
            let changed = match &mut states[successor] {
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

    /// Per instruction, the operand fact of its reachable state (`Plan::operands`).
    fn operand_facts(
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
                let operand = Step::of(instruction.op(), instruction.imm())
                    .map_or(instruction.b(), |step| {
                        step.operand(*instruction, function.registers)
                    });
                Some(state.get(operand, bound).unwrap_or(Slot::Conflict))
            })
            .collect()
    }

    /// Per instruction, the second binding fact of a table copy or segment init (`Plan::seconds`).
    fn second_binding_facts(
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
                    Step::of(instruction.op(), instruction.imm())?.second_binding(*instruction)?;
                state.get(register, function.registers)
            })
            .collect()
    }

    /// Per instruction, the registers its state holds as references (`Plan::references`).
    fn reference_registers(states: &[Option<AnalysisState>]) -> Vec<Vec<u16>> {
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
    fn gc_read_kinds(
        states: &[Option<AnalysisState>],
        instructions: &[WideInstruction],
        function: &Function,
    ) -> Vec<Vec<(u16, Kind)>> {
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
    /// Check `instruction` has a compiled denotation in `state`, and apply its
    /// register writes. `memory` is the function's memory register and the slot it binds.
    fn transfer(
        &self,
        function: &Function,
        instruction: WideInstruction,
        state: &mut AnalysisState,
        callable: &quench_runtime::bitset::BitSet,
        memory: (Option<u16>, &mut Option<u32>),
        result: Option<quench_runtime::WasmType>,
    ) -> Option<()> {
        let step = Step::of(instruction.op(), instruction.imm())?;
        admitted(function, instruction, step, memory.0)?;
        let (memory_register, memory_slot) = memory;
        match step {
            Step::Numeric(operation) => {
                let value = |state: &AnalysisState, register: u16| {
                    wasm_instance_stage::value_kind(state.get(register, function.registers)?)
                };
                wasm_stage::transfer(state, function.registers, instruction, operation, &value)
            }
            Step::Instance(step) => self.transfer_instance(
                function,
                instruction,
                state,
                step,
                (memory_register, memory_slot),
            ),
            Step::Memory(step) => self.transfer_memory(
                function,
                instruction,
                state,
                step,
                (memory_register, *memory_slot),
            ),
            Step::Table(op) => self.transfer_table(
                function,
                instruction,
                state,
                op,
                (memory_register, *memory_slot),
            ),
            Step::Gc(op) => self.transfer_gc(function, instruction, state, op),
            Step::Exception(op) => self.transfer_exception(function, instruction, state, op),
            Step::Flow(flow) => self.transfer_flow(function, instruction, state, flow, result),
            Step::Call(call) => self.transfer_call(function, instruction, state, call, callable),
            Step::Simd(step) => self.transfer_simd(
                function,
                instruction,
                state,
                step,
                (memory_register, memory_slot),
            ),
            Step::Atomic(_) => None,
        }
    }
}
