//! The Wasm driver: when a module compiles, its program and root compiles, escalation and running an offered entry.

use super::*;

#[quench_macros::ext(WasmDriverVm)]
impl Vm {
    /// Whether the runtime compiles Wasm modules whole at their first entry.
    pub(crate) fn wasm_compile_at_first_entry(&self) -> bool {
        self.programs.wasm_modules_compile_at_first_entry()
    }

    /// The unit of a Wasm program's module compile at `root` (`UnitKind::WasmModule`); `None` where
    /// the program is missing, not Wasm, or a root-only compile names no root.
    pub(crate) fn wasm_module_unit(
        &self,
        program: ProgramId,
        root: Option<usize>,
        root_only: bool,
    ) -> Option<admission::CompiledUnit> {
        let code = self.programs.get(program)?;
        let facts = admission::UnitFacts {
            wasm_program: code.kind == quench_runtime::bytecode::ProgramKind::Wasm,
            root_ok: !(root_only && root.is_none()),
            ..Default::default()
        };
        admission::specialize(admission::UnitRequest {
            kind: admission::UnitKind::WasmModule,
            facts,
        })
        .compiled()
    }

    /// Compile each Wasm module whole at its first entry (`Runtime::compile_wasm_eagerly`), as
    /// `unit` (`UnitKind::WasmEager`) says.
    pub(crate) fn compile_wasm_eagerly(&mut self, unit: admission::CompiledUnit) {
        // An execution-only build (no `jit`) compiles no Wasm module at run time.
        #[cfg(feature = "jit")]
        {
            let _ = unit;
            self.programs.compile_wasm_modules_at_first_entry();
        }
        #[cfg(not(feature = "jit"))]
        let _ = unit;
    }

    /// Compile every function of `program` that has a compiled denotation,
    /// with `env` as the instance whose bindings fix global types and memory.
    fn compile_program(
        &self,
        program: ProgramId,
        env: Value,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        self.compile_program_with_diagnostics(program, env, jit_diagnostics_enabled(), unit)
    }

    fn compile_program_with_diagnostics(
        &self,
        program: ProgramId,
        env: Value,
        diagnostics_enabled: bool,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        let root = jit_root_override().ok()?;
        self.compile_program_with_diagnostics_and_root(
            program,
            env,
            diagnostics_enabled,
            root,
            unit,
        )
    }

    fn compile_program_with_diagnostics_and_root(
        &self,
        program: ProgramId,
        env: Value,
        diagnostics_enabled: bool,
        root: Option<usize>,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        self.compile_program_with_diagnostics_and_root_mode(
            program,
            env,
            diagnostics_enabled,
            root,
            false,
            unit,
        )
    }

    /// Compile one explicitly selected Wasm function without its static
    /// `CallKnown` closure. Unselected callees use the existing VM callout
    /// path. This is an opt-in diagnostic tier; normal root compilation keeps
    /// its current closure behavior.
    fn compile_program_with_diagnostics_and_root_mode(
        &self,
        program: ProgramId,
        env: Value,
        diagnostics_enabled: bool,
        root: Option<usize>,
        root_only: bool,
        unit: admission::CompiledUnit,
    ) -> Option<CompiledProgram> {
        // Without the JIT's routes (`jit_routes`) the program runs in the interpreter.
        (crate::jit_routes::jit()?.wasm)(
            self,
            program,
            env,
            diagnostics_enabled,
            root,
            root_only,
            unit,
        )
    }

    #[cfg(test)]
    pub(crate) fn install_compiled_diagnostics_for_test(
        &mut self,
        program: ProgramId,
        env: Value,
    ) -> bool {
        let Some(compiled) = jit_root_override()
            .ok()
            .and_then(|root| self.wasm_module_unit(program, root, false))
            .and_then(|unit| self.compile_program_with_diagnostics(program, env, true, unit))
            .map(Rc::new)
        else {
            return false;
        };
        self.programs.set_compiled(program, Some(compiled));
        true
    }

    #[cfg(test)]
    pub(crate) fn install_compiled_root_for_test(
        &mut self,
        program: ProgramId,
        env: Value,
        root: usize,
    ) -> bool {
        let Some(compiled) = self
            .wasm_module_unit(program, Some(root), false)
            .and_then(|unit| {
                self.compile_program_with_diagnostics_and_root(program, env, true, Some(root), unit)
            })
            .map(Rc::new)
        else {
            return false;
        };
        self.programs.set_compiled(program, Some(compiled));
        true
    }

    #[cfg(test)]
    pub(crate) fn install_compiled_root_only_for_test(
        &mut self,
        program: ProgramId,
        env: Value,
        root: usize,
    ) -> bool {
        let Some(compiled) = self
            .wasm_module_unit(program, Some(root), true)
            .and_then(|unit| {
                self.compile_program_with_diagnostics_and_root_mode(
                    program,
                    env,
                    true,
                    Some(root),
                    true,
                    unit,
                )
            })
            .map(Rc::new)
        else {
            return false;
        };
        self.programs.set_compiled(program, Some(compiled));
        true
    }

    /// Makes the claimed whole compile of selective Wasm module `program` (`WasmModuleTier`).
    fn escalate_wasm_module(&mut self, program: ProgramId, env: Value) {
        // The module's code is about to run natively, so the interpreter's views of it go
        // first, and the compile reuses their memory, unless a frame of it is on the stack,
        // whose lane run may hold their records, or a lane activation deferred beside this
        // call (`runs_beside_activations`), a frame not on it. An interpreted run derives
        // them again.
        if !self.deferred_activations_run(program)
            && !self.frames.iter().any(|frame| frame.program == program)
        {
            self.programs.release_lane_views(program);
            // Their records' addresses name private-name sites' entries (`PrivateSiteHomes`).
            self.private_site_homes.clear();
        }
        let started = jit_diagnostics_enabled().then(std::time::Instant::now);
        let compiled = jit_root_override()
            .ok()
            .and_then(|root| self.wasm_module_unit(program, root, false))
            .and_then(|unit| self.compile_program(program, env, unit))
            .map(Rc::new);
        if let Some(started) = started {
            let bytecodes: usize = self.programs.residual(program).map_or(0, |code| {
                (0..code.functions.len())
                    .filter_map(|index| code.function_get(index))
                    .map(|function| function.code.len())
                    .sum()
            });
            eprintln!(
                "QUENCH_WASM_JIT_STATS {{\"program\":{},\"module_escalated\":true,\"compiled\":{},\"bytecodes\":{},\"compile_ns\":{}}}",
                program.raw(),
                compiled.is_some(),
                bytecodes,
                started.elapsed().as_nanos(),
            );
        }
        self.programs.set_compiled(program, compiled);
    }

    /// Makes the root compile of function `id` of Wasm module `program` and installs it; whether
    /// the tier keeps it.
    fn compile_wasm_root(&mut self, program: ProgramId, env: Value, id: u32) -> bool {
        #[cfg(feature = "jit")]
        {
            let tier = self
                .wasm_module_unit(program, Some(id as usize), false)
                .and_then(|unit| {
                    self.compile_program_with_diagnostics_and_root(
                        program,
                        env,
                        jit_diagnostics_enabled(),
                        Some(id as usize),
                        unit,
                    )
                })
                .map(Rc::new);
            tier.is_some_and(|tier| self.programs.install_wasm_tier(program, id, tier))
        }
        #[cfg(not(feature = "jit"))]
        {
            let _ = (program, env, id);
            false
        }
    }

    /// Runs `compiled`, the code `offer_compiled_in` offered for function `id` of `program`, in
    /// instance `env` with `args`. `None` leaves the call to the interpreter.
    fn run_offered_in(
        &mut self,
        compiled: Rc<CompiledProgram>,
        program: ProgramId,
        env: Value,
        id: u32,
        args: CompiledArgs<'_>,
    ) -> Option<Result<Value, JsError>> {
        let result = self.run_offered_entry(&compiled, program, env, id, args);
        if let Some(stats) = &compiled.diagnostics
            && result.is_none()
            && let Some(fallbacks) = stats.interpreter_fallback_entries.get(id as usize)
        {
            fallbacks.set(fallbacks.get().saturating_add(1));
        }
        result
    }

    /// The run of `run_offered_in`, which leaves the call to the interpreter where it is `None`.
    fn run_offered_entry(
        &mut self,
        compiled: &Rc<CompiledProgram>,
        program: ProgramId,
        env: Value,
        id: u32,
        args: CompiledArgs<'_>,
    ) -> Option<Result<Value, JsError>> {
        let function = compiled.function(id as usize)?;
        let (record, (base, length)) = self.publish_wasm_instance(compiled, env, program)?;
        let raw = self.compiled_raw_args(args, &function.params)?;
        let marker = 0u8;
        let stack_pointer = std::hint::black_box(&marker as *const u8 as usize);
        let mut counts = OfferedCounts::default();
        let mut context = self.offered_context(
            env,
            program,
            stack_pointer,
            &mut counts,
            compiled.diagnostics.is_some(),
        );
        // SAFETY: the record belongs to the environment the call runs in.
        context.enter(unsafe { &*record });
        let mut out = 0u64;
        let native_entry_should_sample = compiled.note_native_entry(id as usize);
        let native_entry_sample_started = native_entry_should_sample.then(std::time::Instant::now);
        // SAFETY: the entry is compiled code for this function's signature; the context, arguments and result outlive the call,
        // and the memory view stays valid because compiled code never grows memory.
        let status = unsafe {
            enter_wasm(
                &mut context,
                base,
                length,
                raw.as_ptr(),
                &mut out,
                function.entry,
            )
        };
        if let Some(started) = native_entry_sample_started {
            compiled.finish_native_entry_sample(id as usize, started);
        }
        if let Some(stats) = &compiled.diagnostics {
            counts.record(stats);
        }
        self.offered_outcome(status, &mut context, function.result, program, out)
    }

    /// The outcome of an offered entry that returned `status`: a termination, a raised error or
    /// panic, a trap, or else its `out` value.
    fn offered_outcome(
        &mut self,
        status: u32,
        context: &mut CallContext,
        result: Option<quench_runtime::WasmType>,
        program: ProgramId,
        out: u64,
    ) -> Option<Result<Value, JsError>> {
        if i64::from(status) == TERMINATED_STATUS {
            return Some(Err(JsError::execution_terminated()));
        }
        if i64::from(status) == RAISED_STATUS {
            return match context.raised.take()? {
                Raised::Error(error) => Some(Err(error)),
                Raised::Panic(panic) => std::panic::resume_unwind(panic),
            };
        }
        if status != 0 {
            let trap = TRAPS[status as usize - 1];
            return Some(Err(JsError::wasm_trap_error(trap)));
        }
        Some(Ok(self.offered_value(result, program, out)?))
    }

    /// The call context of one offered run, whose callout counts compiled code bumps through
    /// raw pointers into `counts` where `diagnostics` keeps them.
    fn offered_context(
        &mut self,
        env: Value,
        program: ProgramId,
        stack_pointer: usize,
        counts: &mut OfferedCounts,
        diagnostics: bool,
    ) -> CallContext {
        let pointers = counts.pointers(diagnostics);
        let head = self.offered_head(env, program, stack_pointer, pointers);
        CallContext {
            head,
            interrupt_owner: std::ptr::null(),
            instance: std::ptr::null(),
            native_roots: &mut *self.native_roots,
            memory_grow: wasm_memory_stage::memory_grow_callout as *const () as usize,
            wasm_gc_records: self
                .heap_reads()
                .wasm_gc_record_base()
                .map_or(0, |base| base as usize),
        }
    }

    /// The ABI prefix of an offered run's call context (`CallContextFields`), its callout counts
    /// given by `pointers`.
    fn offered_head(
        &mut self,
        env: Value,
        program: ProgramId,
        stack_pointer: usize,
        pointers: (*mut u64, *mut u64, *mut u64, *mut u64),
    ) -> CallContextFields {
        let (
            import_callouts_ptr,
            known_callouts_ptr,
            reference_callouts_ptr,
            emscripten_memcpy_fast_path_hits_ptr,
        ) = pointers;
        let poll = self.execution_interrupt.poll_page();
        CallContextFields {
            stack_limit: stack_pointer.saturating_sub(COMPILED_STACK_BUDGET),
            interrupt: self.execution_interrupt.attention_flag(),
            table: std::ptr::null(),
            vm: (self as *mut Self).cast(),
            env,
            entry_stack: 0,
            guard_start: 0,
            guard_end: 0,
            globals: std::ptr::null(),
            table_words: std::ptr::null(),
            callout: import_callout as Callout as usize,
            call_reference: reference_callout as ReferenceCallout as usize,
            compiled: std::ptr::null(),
            program,
            import_callouts: import_callouts_ptr,
            known_callouts: known_callouts_ptr,
            reference_callouts: reference_callouts_ptr,
            memory: Value::UNDEFINED,
            memory_length: 0,
            raised: None,
            call_reference_diagnostic: 0,
            reference_call_sites: std::ptr::null(),
            reference_call_site_count: 0,
            poll_start: poll.map_or(0, |(start, _)| start),
            poll_end: poll.map_or(0, |(start, bytes)| start + bytes),
            emscripten_memcpy_fast_path_hits: emscripten_memcpy_fast_path_hits_ptr,
            import_callout_counts: std::ptr::null(),
            import_callout_count: 0,
            adapter_payload: std::ptr::null_mut(),
        }
    }

    /// The value an offered run returns from its entry's `out` register, of the entry's `result` type.
    fn offered_value(
        &mut self,
        result: Option<quench_runtime::WasmType>,
        program: ProgramId,
        out: u64,
    ) -> Option<Value> {
        match result {
            Some(ty) => match Kind::of(ty)? {
                Kind::I32 => Some(Value::integer(out as u32 as i32)),
                Kind::I64 => Some(self.encode_bits64(out)),
                Kind::Reference => Some(Value::from_bits(out)),
            },
            None => self.programs.constant(program, VOID_RESULT_CONSTANT),
        }
    }
}

/// The callout counts of one offered run, which compiled code bumps through raw pointers (null
/// where the program keeps no diagnostics).
#[derive(Default)]
struct OfferedCounts {
    import: u64,
    known: u64,
    reference: u64,
    emscripten_memcpy_fast_path_hits: u64,
}

impl OfferedCounts {
    /// Pointers to the counts for compiled code to bump, in the order of the call context's
    /// `import_callouts`, `known_callouts`, `reference_callouts` and `emscripten_memcpy_fast_path_hits`.
    fn pointers(&mut self, diagnostics: bool) -> (*mut u64, *mut u64, *mut u64, *mut u64) {
        if diagnostics {
            (
                &mut self.import as *mut u64,
                &mut self.known as *mut u64,
                &mut self.reference as *mut u64,
                &mut self.emscripten_memcpy_fast_path_hits as *mut u64,
            )
        } else {
            (
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        }
    }

    /// Adds the counts to the diagnostics of the program they ran in.
    fn record(&self, stats: &quench_runtime::vm::engine_types::WasmJitDiagnostics) {
        stats.compiled_to_vm_callouts.set(
            stats
                .compiled_to_vm_callouts
                .get()
                .saturating_add(self.import)
                .saturating_add(self.known)
                .saturating_add(self.reference),
        );
        stats.compiled_import_callouts.set(
            stats
                .compiled_import_callouts
                .get()
                .saturating_add(self.import),
        );
        stats.compiled_known_callouts.set(
            stats
                .compiled_known_callouts
                .get()
                .saturating_add(self.known),
        );
        stats.compiled_reference_callouts.set(
            stats
                .compiled_reference_callouts
                .get()
                .saturating_add(self.reference),
        );
        stats.emscripten_memcpy_fast_path_hits.set(
            stats
                .emscripten_memcpy_fast_path_hits
                .get()
                .saturating_add(self.emscripten_memcpy_fast_path_hits),
        );
    }
}
