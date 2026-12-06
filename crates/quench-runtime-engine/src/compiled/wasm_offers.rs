//! Offering Wasm entries to compiled code: offers, compiled runs, the general loop's Wasm tiers and imported calls.

use super::*;

#[path = "wasm_offers/imports.rs"]
mod imports;
pub use imports::CompiledVm5;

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
            let frame = self.call_stack.frames.get(caller)?;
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
            let frame = self.call_stack.frames.get(caller)?;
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
        if !self.lanes.execution_mode.compiles() {
            return None;
        }
        // The common entry: the program's whole compile holds the function, which no counter,
        // escalation or tier changes (the decisions below all start from a missing artifact).
        if let Some(Some(baseline)) = self.program_state.programs.compiled(program)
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
        if !cfg!(feature = "jit") || !self.lanes.execution_mode.compiles() {
            return None;
        }
        let wasm_root_only = jit_wasm_root_only_enabled() && self.is_wasm_residual(program);
        let wasm_root_first = jit_wasm_root_first_enabled() && self.is_wasm_residual(program);
        self.decide_compiled(program, env, wasm_root_only, wasm_root_first);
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

    /// Whether `program` is the residual code of a Wasm module.
    fn is_wasm_residual(&self, program: ProgramId) -> bool {
        self.program_state
            .programs
            .residual(program)
            .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm)
    }

    /// The compile decision of `program`, taken by its first entry: the decision already made, or
    /// the compile the root modes or the program's entry make due.
    fn decide_compiled(
        &mut self,
        program: ProgramId,
        env: Value,
        root_only: bool,
        root_first: bool,
    ) -> Option<Rc<CompiledProgram>> {
        match self.program_state.programs.compiled(program) {
            Some(compiled) => compiled,
            None => {
                if self.is_wasm_residual(program) {
                    self.core.host.before_native_compilation();
                }
                if root_only || root_first {
                    self.compile_root_mode(program, env, root_first)
                } else if self.is_wasm_residual(program)
                    && self
                        .program_state
                        .programs
                        .wasm_module_starts_interpreted(program)
                {
                    // A Wasm module starts in the interpreter and compiles whole once it runs
                    // long (`WasmModuleTier`); a small one compiles whole below, at once.
                    self.program_state.programs.set_compiled(program, None);
                    None
                } else {
                    self.compile_entry_program(program, env)
                }
            }
        }
    }

    /// The decision of a diagnostic root mode: the root `QUENCH_DEV=wasm-root` names is compiled
    /// alone (`root_first` keeps its callees' tiers open), else the root is none.
    fn compile_root_mode(
        &mut self,
        program: ProgramId,
        env: Value,
        root_first: bool,
    ) -> Option<Rc<CompiledProgram>> {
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
            report_root_compile_failure(program, root, root_first, started);
        }
        self.settle_compile_decision(program, compiled)
    }

    /// The decision of a program outside the diagnostic root modes: its whole compile, or the
    /// compile of its module's entry.
    fn compile_entry_program(
        &mut self,
        program: ProgramId,
        env: Value,
    ) -> Option<Rc<CompiledProgram>> {
        let diagnose = jit_diagnostics_enabled()
            && self
                .programs
                .get(program)
                .is_some_and(|code| code.kind == quench_runtime::bytecode::ProgramKind::Wasm);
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
        self.settle_compile_decision(program, compiled)
    }

    /// Records `compiled` as `program`'s decision, settles its Wasm module tier and gives the
    /// program's code after the settlement.
    fn settle_compile_decision(
        &mut self,
        program: ProgramId,
        compiled: Option<Rc<CompiledProgram>>,
    ) -> Option<Rc<CompiledProgram>> {
        self.program_state.programs.set_compiled(program, compiled);
        self.program_state.programs.settle_wasm_module_tier(program);
        self.program_state.programs.compiled(program).flatten()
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
            && matches!(
                self.vm.program_state.programs.compiled(self.program),
                Some(None)
            )
            && self
                .vm
                .program_state
                .programs
                .note_wasm_module_entry(self.program)
    }

    fn compile_whole(&mut self) -> quench_runtime::staged::wasm_activation::Compile {
        use quench_runtime::staged::wasm_activation::Compile;
        if !self
            .vm
            .program_state
            .programs
            .claim_wasm_module_escalation(self.program)
        {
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
            && (!self.root_first
                || self
                    .vm
                    .program_state
                    .programs
                    .compiled(self.program)
                    .flatten()
                    .is_some())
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

/// The diagnostic line of a root-mode compile that failed (`QUENCH_WASM_JIT_STATS`).
fn report_root_compile_failure(
    program: ProgramId,
    root: Option<usize>,
    root_first: bool,
    started: Option<std::time::Instant>,
) {
    let mode_field = if root_first {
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
