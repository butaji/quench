//! Offering Wasm entries to compiled code: offers, compiled runs, the general loop's Wasm tiers and imported calls.

use super::*;

#[quench_macros::ext(WasmOffersVm)]
impl Vm {
    /// The native code a known call of function `id` from frame `caller` runs, offered as the
    /// general loop's native entry (`wasm_activation::enter_native`) asks: the code a tier holds,
    /// after the tiers' entry counters and compiles this entry makes (`offer_compiled_in`).
    /// `None` where no tier runs it: the interpreter takes the call.
    pub(crate) fn offer_compiled(&mut self, caller: usize, id: u32) -> Option<Rc<CompiledProgram>> {
        #[cfg(feature = "jit")]
        {
            self.offer_compiled_compiled(caller, id)
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (caller, id);
            None
        }
    }

    #[cfg(feature = "jit")]
    fn offer_compiled_compiled(&mut self, caller: usize, id: u32) -> Option<Rc<CompiledProgram>> {
        let (program, env) = {
            let frame = self.frames.get(caller)?;
            (frame.program, frame.env)
        };
        self.offer_compiled_in(program, env, id)
    }

    /// Runs the code `offer_compiled` offered for function `id`, with arguments from frame
    /// `caller`'s register `window`. `None` leaves the call to the interpreter.
    pub(crate) fn run_offered(
        &mut self,
        compiled: Rc<CompiledProgram>,
        caller: usize,
        id: u32,
        window: quench_runtime::bytecode::RegisterWindow,
    ) -> Option<Result<Value, JsError>> {
        #[cfg(feature = "jit")]
        {
            self.run_offered_compiled(compiled, caller, id, window)
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (compiled, caller, id, window);
            None
        }
    }

    #[cfg(feature = "jit")]
    fn run_offered_compiled(
        &mut self,
        compiled: Rc<CompiledProgram>,
        caller: usize,
        id: u32,
        window: quench_runtime::bytecode::RegisterWindow,
    ) -> Option<Result<Value, JsError>> {
        let (program, env) = {
            let frame = self.frames.get(caller)?;
            (frame.program, frame.env)
        };
        let args = CompiledArgs::RegisterWindow {
            caller,
            base: usize::from(window.base),
            count: usize::from(window.count),
        };
        self.run_offered_in(compiled, program, env, id, args)
    }

    /// Runs the code the tiers offered for function `id` of `program` (`wasm_activation::offer_entry`)
    /// in instance `env`, with encoded Wasm `args`. `None` leaves the call to the interpreter.
    pub(crate) fn run_offered_values(
        &mut self,
        compiled: Rc<CompiledProgram>,
        program: ProgramId,
        env: Value,
        id: u32,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        #[cfg(feature = "jit")]
        {
            self.run_offered_in(compiled, program, env, id, CompiledArgs::Values(args))
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (compiled, program, env, id, args);
            None
        }
    }

    /// Run function `id` of `program` in instance `env` as native code, with
    /// encoded Wasm `args`. `None` leaves the call to the interpreter, which
    /// is then exactly where the call would otherwise have gone.
    pub(crate) fn run_compiled(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
        args: &[Value],
    ) -> Option<Result<Value, JsError>> {
        #[cfg(feature = "jit")]
        {
            self.run_compiled_inner(program, env, id, CompiledArgs::Values(args))
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, env, id, args);
            None
        }
    }

    /// Convert an owned argument window or a public Wasm value slice into the
    /// raw scalar words expected by a compiled entry. The register borrow is
    /// confined to this conversion and ends before native code can call back
    /// into the VM.
    fn compiled_raw_args(
        &self,
        args: CompiledArgs<'_>,
        params: &[quench_runtime::WasmType],
    ) -> Option<smallvec::SmallVec<[u64; 8]>> {
        let values = match args {
            CompiledArgs::Values(values) => values,
            CompiledArgs::RegisterWindow {
                caller,
                base,
                count,
            } => self
                .frames
                .get(caller)?
                .registers
                .get(base..base.checked_add(count)?)?,
        };
        if values.len() != params.len() {
            return None;
        }
        let mut raw = smallvec::SmallVec::new();
        for (value, ty) in values.iter().zip(params) {
            raw.push(match Kind::of(*ty)? {
                Kind::I32 => u64::from(value.wasm_bits32()),
                Kind::I64 => self.decode_bits64(*value)?,
                Kind::Reference => value.to_bits(),
            });
        }
        Some(raw)
    }

    fn run_compiled_inner(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
        args: CompiledArgs<'_>,
    ) -> Option<Result<Value, JsError>> {
        let compiled = self.offer_compiled_in(program, env, id)?;
        self.run_offered_in(compiled, program, env, id, args)
    }

    /// The tiers' answer to an entry of function `id` of `program` in instance `env`: the code
    /// that runs it natively, after the entry's counters and the compiles it makes due (the
    /// program's first decision, a selective module's whole compile, a hot root's tier). `None`
    /// where no tier holds it, which is noted as the function's interpreter fallback.
    #[inline(always)]
    fn offer_compiled_in(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
    ) -> Option<Rc<CompiledProgram>> {
        if self.execution_mode != ExecutionMode::Compiled {
            return None;
        }
        // The common entry: the program's whole compile holds the function, which no counter,
        // escalation or tier changes (the decisions below all start from a missing artifact).
        if let Some(Some(baseline)) = self.programs.compiled(program)
            && baseline.has_function(id as usize)
        {
            return Some(baseline);
        }
        self.offer_compiled_cold(program, env, id)
    }

    /// `offer_compiled_in` of a function the program's whole compile does not hold.
    #[cold]
    #[inline(never)]
    fn offer_compiled_cold(
        &mut self,
        program: ProgramId,
        env: Value,
        id: u32,
    ) -> Option<Rc<CompiledProgram>> {
        if !cfg!(feature = "jit") || self.execution_mode != ExecutionMode::Compiled {
            return None;
        }
        let wasm_root_only = jit_wasm_root_only_enabled()
            && self
                .programs
                .residual(program)
                .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm);
        let wasm_root_first = jit_wasm_root_first_enabled()
            && self
                .programs
                .residual(program)
                .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm);
        let _decided = match self.programs.compiled(program) {
            Some(compiled) => compiled,
            None => {
                if self
                    .programs
                    .residual(program)
                    .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm)
                {
                    self.host.before_native_compilation();
                }
                if wasm_root_only || wasm_root_first {
                    // This explicit diagnostic mode compiles only the
                    // function named by QUENCH_DEV=wasm-root=N. Root-only mode
                    // keeps its callees in the VM; root-first mode allows a
                    // hot callee to enter the existing bounded tier below.
                    let diagnose = jit_diagnostics_enabled();
                    let started = diagnose.then(std::time::Instant::now);
                    let root = jit_root_override().ok().flatten();
                    let compiled = root
                        .and_then(|root| {
                            self.wasm_module_unit(program, Some(root), true)
                                .and_then(|unit| {
                                    self.compile_program_with_diagnostics_and_root_mode(
                                        program,
                                        env,
                                        diagnose,
                                        Some(root),
                                        true,
                                        unit,
                                    )
                                })
                        })
                        .map(Rc::new);
                    if diagnose && compiled.is_none() {
                        let mode_field = if wasm_root_first {
                            "\"root_first\":true"
                        } else {
                            "\"root_only\":true"
                        };
                        eprintln!(
                            "QUENCH_WASM_JIT_STATS {{\"program\":{},{},\"compile_failed\":true,\"root\":{},\"compile_ns\":{}}}",
                            program.raw(),
                            mode_field,
                            root.map_or_else(|| "null".to_owned(), |root| root.to_string()),
                            started
                                .expect("diagnostic timer started")
                                .elapsed()
                                .as_nanos(),
                        );
                    }
                    self.programs.set_compiled(program, compiled);
                    self.programs.settle_wasm_module_tier(program);
                    self.programs.compiled(program).flatten()
                } else if self
                    .programs
                    .residual(program)
                    .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm)
                    && self.programs.wasm_module_starts_interpreted(program)
                {
                    // A Wasm module starts in the interpreter and compiles whole once it runs
                    // long (`WasmModuleTier`); a small one compiles whole below, at once.
                    self.programs.set_compiled(program, None);
                    None
                } else {
                    let diagnose = jit_diagnostics_enabled()
                        && self.programs.get(program).is_some_and(|code| {
                            code.kind == quench_runtime::bytecode::ProgramKind::Wasm
                        });
                    let started = diagnose.then(std::time::Instant::now);
                    let compiled = jit_root_override()
                        .ok()
                        .and_then(|root| self.wasm_module_unit(program, root, false))
                        .and_then(|unit| self.compile_program(program, env, unit))
                        .map(Rc::new);
                    if diagnose && compiled.is_none() {
                        let total_functions = self
                            .programs
                            .get(program)
                            .map_or(0, |code| code.functions.len());
                        eprintln!(
                            "QUENCH_WASM_JIT_STATS {{\"program\":{},\"compile_attempts\":1,\"compile_failed\":true,\"total_functions\":{},\"compile_ns\":{}}}",
                            program.raw(),
                            total_functions,
                            started
                                .expect("diagnostic timer started")
                                .elapsed()
                                .as_nanos(),
                        );
                    }
                    self.programs.set_compiled(program, compiled);
                    self.programs.settle_wasm_module_tier(program);
                    self.programs.compiled(program).flatten()
                }
            }
        };
        // The program's first entry decided its whole compile above; the entry's counters and the
        // compiles they make due are the staged rule both interpreters run.
        let mut tiers = GeneralTiers {
            vm: self,
            program,
            env,
            root_only: wasm_root_only,
            root_first: wasm_root_first,
        };
        match quench_runtime::staged::wasm_activation::offer_entry(&mut tiers, id) {
            quench_runtime::staged::wasm_activation::EntryOffer::Held(code) => Some(code),
            _ => None,
        }
    }
}

/// The general loop's tiers for one Wasm entry (`wasm_activation::offer_entry`): it makes the
/// compiles an entry makes due in place. `root_only` and `root_first` are the diagnostic root modes.
struct GeneralTiers<'a> {
    vm: &'a mut Vm,
    program: ProgramId,
    env: Value,
    root_only: bool,
    root_first: bool,
}

impl quench_runtime::staged::wasm_activation::WasmEntryTiers for GeneralTiers<'_> {
    type Code = Rc<CompiledProgram>;

    fn whole(&mut self, function: u32) -> Option<Rc<CompiledProgram>> {
        self.vm
            .programs
            .compiled(self.program)
            .flatten()
            .filter(|compiled| compiled.has_function(function as usize))
    }

    fn note_module_work(&mut self) -> bool {
        !self.root_only
            && !self.root_first
            && matches!(self.vm.programs.compiled(self.program), Some(None))
            && self.vm.programs.note_wasm_module_entry(self.program)
    }

    fn compile_whole(&mut self) -> quench_runtime::staged::wasm_activation::Compile {
        use quench_runtime::staged::wasm_activation::Compile;
        if !self.vm.programs.claim_wasm_module_escalation(self.program) {
            return Compile::Refused;
        }
        self.vm.escalate_wasm_module(self.program, self.env);
        Compile::Made
    }

    fn root(&mut self, function: u32) -> Option<Rc<CompiledProgram>> {
        self.vm
            .programs
            .wasm_tier_containing(self.program, function)
    }

    /// Root-first mode earns further tiering only after its selected root produced an artifact:
    /// where admission failed, the workload stays in the interpreter instead of silently becoming
    /// ordinary selective tiering.
    fn root_admissible(&mut self, function: u32) -> bool {
        !self.root_only
            && (!self.root_first || self.vm.programs.compiled(self.program).flatten().is_some())
            && self
                .vm
                .programs
                .wasm_root_admissible(self.program, function)
    }

    fn note_root_entry(&mut self, function: u32) -> bool {
        self.vm
            .programs
            .note_wasm_root_entry(self.program, function, false)
    }

    fn compile_root(&mut self, function: u32) -> quench_runtime::staged::wasm_activation::Compile {
        use quench_runtime::staged::wasm_activation::Compile;
        if self.vm.compile_wasm_root(self.program, self.env, function) {
            Compile::Made
        } else {
            Compile::Refused
        }
    }

    fn note_fallback(&mut self, function: u32) {
        self.vm
            .programs
            .has_compiled_function_or_note_fallback(self.program, function as usize);
    }
}

#[quench_macros::ext(CompiledVm5)]
impl Vm {
    /// Call imported `function` of `program` in instance `env` with the Wasm
    /// bits at `args`, storing its result's bits at `out`.
    ///
    /// # Safety
    /// `args` holds a word per parameter of the import and `out` one word.
    unsafe fn call_import(
        &mut self,
        program: ProgramId,
        env: Value,
        function: u32,
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
        args: *const u64,
        out: *mut u64,
    ) -> Result<(), JsError> {
        let code = self
            .programs
            .get(program)
            .ok_or_else(|| JsError::validation("missing compiled Wasm program".into()))?;
        let (params, result_type) = self.import_shape(program, function)?;
        let callee = self.import_callee(program, &code, env, function)?;
        let receiver = self.void_receiver(program)?;
        let result = {
            // Allocation never collects, so the encoded arguments stay live
            // until the ordinary callout roots them.
            // SAFETY: the caller passes a word per parameter.
            let values = unsafe { self.import_values(&params, args) };
            if let Some(bits) =
                self.run_defined_import(program, env, function, &values, result_type)?
            {
                // SAFETY: the caller passes a result word.
                unsafe { *out = bits };
                return Ok(());
            }
            self.call_import_callee(
                program,
                &code,
                callee,
                receiver,
                &values,
                current_memory,
                memcpy_fast_path_hits,
            )?
        };
        // SAFETY: the caller passes a result word.
        unsafe { self.store_import_result(program, result, result_type, out) }
    }

    /// Stores the bits of `result`, if the import has a result, at `out`.
    ///
    /// # Safety
    /// `out` is a result word the caller passes.
    unsafe fn store_import_result(
        &self,
        program: ProgramId,
        result: Value,
        result_type: Option<quench_runtime::WasmType>,
        out: *mut u64,
    ) -> Result<(), JsError> {
        if result_type.is_some() {
            let bits = wasm_call_vm::result_bits(self, program, result, result_type)?;
            // SAFETY: the caller passes a result word.
            unsafe { *out = bits };
        }
        Ok(())
    }

    /// The parameter types of imported `function` of `program`, and its result type.
    fn import_shape(
        &self,
        program: ProgramId,
        function: u32,
    ) -> Result<
        (
            smallvec::SmallVec<[quench_runtime::WasmType; 8]>,
            Option<quench_runtime::WasmType>,
        ),
        JsError,
    > {
        let signature = self
            .programs
            .wasm_signatures(program)
            .and_then(|signatures| signatures.get(function as usize))
            .ok_or_else(|| JsError::validation("missing Wasm import signature".into()))?;
        Ok((
            signature
                .params
                .iter()
                .copied()
                .collect::<smallvec::SmallVec<[quench_runtime::WasmType; 8]>>(),
            signature.results.first().copied(),
        ))
    }

    /// The function reference of imported `function` in instance `env`, resolved with
    /// `program` active.
    fn import_callee(
        &mut self,
        program: ProgramId,
        code: &ResidualProgram,
        env: Value,
        function: u32,
    ) -> Result<Value, JsError> {
        let active_program = self.replace_active_program(program);
        let callee = self.wasm_function_reference(code, function, env);
        self.set_active_program(active_program);
        callee
    }

    /// The `this` value of an import call: the void constant of `program`.
    fn void_receiver(&self, program: ProgramId) -> Result<Value, JsError> {
        self.programs
            .constant(program, VOID_RESULT_CONSTANT)
            .ok_or_else(|| JsError::validation("missing Wasm void constant".into()))
    }

    /// The values of the Wasm `params` words at `args`, for a callout's arguments.
    ///
    /// # Safety
    /// `args` holds a word per parameter.
    unsafe fn import_values(
        &mut self,
        params: &[quench_runtime::WasmType],
        args: *const u64,
    ) -> smallvec::SmallVec<[Value; 8]> {
        let mut values: smallvec::SmallVec<[Value; 8]> = smallvec::SmallVec::new();
        for (offset, ty) in params.iter().enumerate() {
            // SAFETY: the caller passes a word per parameter.
            let bits = unsafe { *args.add(offset) };
            values.push(wasm_word_value(self, *ty, bits));
        }
        values
    }

    /// Runs the compiled body of defined import `defined` of `program` on `values`, giving its
    /// result bits, or `None` when there is no compiled body to run.
    fn run_defined_import(
        &mut self,
        program: ProgramId,
        env: Value,
        function: u32,
        values: &[Value],
        result_type: Option<quench_runtime::WasmType>,
    ) -> Result<Option<u64>, JsError> {
        let defined = self
            .programs
            .wasm_signatures(program)
            .and_then(|signatures| signatures.defined_index(function));
        let Some(defined) = defined else {
            return Ok(None);
        };
        let active_program = self.replace_active_program(program);
        let compiled = self.run_compiled(program, env, defined, values);
        self.set_active_program(active_program);
        if let Some(compiled) = compiled {
            let result = compiled?;
            let bits = wasm_call_vm::result_bits(self, program, result, result_type)?;
            return Ok(Some(bits));
        }
        Ok(None)
    }

    /// Calls `callee` with `receiver` as `this`: a host import of a JavaScript function runs
    /// as a compiled wrapper call, else the ordinary call.
    fn call_import_callee(
        &mut self,
        program: ProgramId,
        code: &ResidualProgram,
        callee: Value,
        receiver: Value,
        values: &[Value],
        current_memory: Value,
        memcpy_fast_path_hits: *mut u64,
    ) -> Result<Value, JsError> {
        let js_import = self
            .host_import_js_target(callee)
            .filter(|(_, _, signature)| values.len() == signature.params.len());
        if let Some((target, memcpy_capture, signature)) = js_import {
            self.call_compiled_js_wasm_import(
                program,
                code,
                callee,
                target,
                memcpy_capture,
                &signature,
                receiver,
                values,
                current_memory,
                memcpy_fast_path_hits,
            )
        } else {
            self.call_value(code, callee, receiver, values)
        }
    }
}
