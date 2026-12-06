//! The JavaScript tier's entries: the tier of a function at a frame's entry, the compiled call
//! a same-program caller makes, the direct entry of a frameless activation, and the tier's
//! inline predicates.

use super::*;
use quench_runtime::vm::program_store::JsTierState;

/// The `Return` a function ends at: its last record's PC and instruction, where it is one.
fn final_return(function: &Function) -> Option<(usize, WideInstruction)> {
    let pc = function.code.len().checked_sub(1)?;
    let terminal = function.code.get(pc)?.as_wide();
    meaning_compiled::is_return(terminal).then_some((pc, terminal))
}

#[quench_macros::ext(CompiledVm4)]
impl Vm {
    /// Try the per-function JavaScript tier at an already-initialized frame's
    /// entry. A guard miss leaves the frame untouched so the interpreter can
    /// run from the same bytecode PC.
    pub(crate) fn js_jit_at_entry(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        // The Cranelift tiers' gate (`UnitKind::Entry`) comes before any entry is counted.
        let unit = admission::specialize(admission::UnitRequest {
            kind: admission::UnitKind::Entry,
            facts: admission::UnitFacts::default(),
        })
        .compiled()?;
        if program.kind == quench_runtime::bytecode::ProgramKind::Wasm {
            return None;
        }
        let function = program.function_get(entry.function as usize)?;
        #[cfg(test)]
        if !self
            .program_state
            .programs
            .js_entry_specializations_enabled()
        {
            return None;
        }
        let tier = self.claimed_tier(program, entry)?;
        let params = usize::from(function.params);
        let arguments = entry.parameters.get(..params)?;
        let numeric = arguments.iter().all(|value| value.as_number().is_some());
        self.program_state.programs.record_js_jit_entry(
            entry.program,
            entry.function,
            numeric,
            function.params,
        );
        let compiled = self.compiled_for_entry(entry, numeric, unit, tier)?;
        if compiled.params() != params {
            return None;
        }
        self.program_state
            .programs
            .record_js_jit_native_entry(entry.program, entry.function);
        let poll_page = self.compiled_poll_page();
        let value = compiled.call(arguments, &self.lanes.execution_interrupt, poll_page)?;
        let (last_pc, terminal) = final_return(function)?;
        Some((last_pc, terminal.register_a(), value))
    }

    /// The tier state of the function an entry claims; `None` where no entry path claims it,
    /// which the diagnostics observe.
    fn claimed_tier(
        &mut self,
        program: &ResidualProgram,
        entry: &TierEntry,
    ) -> Option<Option<JsTierState>> {
        // Most entries are of functions no entry path can claim.
        if !entry.facts.candidate {
            self.observe_unclaimed(program, entry);
            return None;
        }
        let tier = self
            .program_state
            .programs
            .js_tier(entry.program, entry.function);
        if matches!(
            tier.as_ref(),
            Some(JsTierState::Unsupported | JsTierState::Rejected { .. })
        ) {
            self.observe_unclaimed(program, entry);
            return None;
        }
        Some(tier)
    }

    /// Notes an entry of a function no entry path claims, for the diagnostics.
    fn observe_unclaimed(&mut self, program: &ResidualProgram, entry: &TierEntry) {
        self.program_state.programs.observe_unclaimed_entry(
            program,
            entry.program,
            entry.function,
            &entry.parameters,
        );
    }

    /// The compiled body a numeric entry runs. Without one, the entry notes the function for
    /// promotion and runs nothing: BaseJIT's rows and the residual run it.
    fn compiled_for_entry<U>(
        &mut self,
        entry: &TierEntry,
        numeric: bool,
        unit: U,
        tier: Option<JsTierState>,
    ) -> Option<Rc<CompiledJsFunction>> {
        match tier {
            Some(JsTierState::Compiled(compiled)) => numeric.then_some(compiled),
            Some(JsTierState::Unsupported | JsTierState::Rejected { .. }) => None,
            Some(JsTierState::Hot { .. } | JsTierState::PromotionPending) | None => {
                let _ = (
                    self.program_state.programs.note_js_function_entry(
                        entry.program,
                        entry.function,
                        numeric,
                        numeric,
                    ),
                    unit,
                );
                None
            }
        }
    }

    /// Records a compile for the diagnostics: its time, the installed code's size, and why
    /// nothing was installed.
    fn record_js_tier_compile(
        &mut self,
        program_id: ProgramId,
        function_id: u32,
        started: std::time::Instant,
        installed: Option<&CompiledJsFunction>,
        rejection: Option<&'static str>,
    ) {
        self.program_state.programs.record_js_jit_compile(
            program_id,
            function_id,
            u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX),
            installed.map_or(0, CompiledJsFunction::mapped_bytes),
            installed.is_some(),
            rejection,
        );
    }

    /// The JavaScript tier's direct entry of a plain call of a same-program user function,
    /// before any callee frame is pushed: the general loop's in-loop and known calls and the
    /// lane's frame calls (`frame_call_in_lane`) make it. Only an already-promoted function
    /// enters; its native subset is pure and has a guarded Number ABI. A call that returns
    /// its callee's completion (`returns`) completes its caller, so it and every guard miss
    /// stay on the ordinary frame path.
    pub(crate) fn js_jit_compiled_call(
        &mut self,
        program: &ResidualProgram,
        (program_id, function_id): (ProgramId, u32),
        returns: bool,
        arguments: &[Value],
    ) -> Option<Value> {
        if returns
            || !self.tier_may_run(crate::compiled::admission::Tier::ANY)
            || program_id != self.program_state.active_program
            || program.kind == quench_runtime::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        let (programs, interrupt) = (
            &mut self.program_state.programs,
            &self.lanes.execution_interrupt,
        );
        let function = program.function_get(function_id as usize)?;
        let diagnostics = programs.js_jit_diagnostics_enabled();
        let native_result = {
            let compiled = match programs.js_tier_ref(program_id, function_id)? {
                JsTierState::Compiled(compiled) => compiled.as_ref(),
                _ => return None,
            };
            if compiled.params() != usize::from(function.params) {
                return None;
            }
            direct_call(compiled, arguments, interrupt)
        };
        if diagnostics {
            programs.record_js_jit_entry(program_id, function_id, true, function.params);
            programs.record_js_jit_native_entry(program_id, function_id);
        }
        native_result
    }

    /// The direct run of `function`'s compiled body a frameless activation keeps
    /// (`LaneView::tier_direct`): where its body reads only its parameters
    /// (`CompiledJsFunction::direct_callable`) and ends in a `Return`, which its result
    /// completes.
    pub(crate) fn direct_tier_entry(
        &self,
        program: &ResidualProgram,
        id: ProgramId,
        function: u32,
    ) -> Option<DirectTierEntry> {
        let JsTierState::Compiled(compiled) =
            self.program_state.programs.js_tier_ref(id, function)?
        else {
            return None;
        };
        let body = program.function_get(function as usize)?;
        let params = usize::from(body.params);
        (compiled.params() == params).then_some(())?;
        let (return_pc, terminal) = final_return(body)?;
        Some(DirectTierEntry {
            compiled: Rc::downgrade(compiled),
            return_pc,
            return_register: terminal.register_a(),
            function: (id, function),
            params: body.params,
        })
    }

    /// Runs `entry` on a frameless activation's `parameters`, as `js_jit_compiled_call` runs
    /// the body: the `Return` to continue at, its register and the result; `None` where an
    /// argument is no Number the body's guards admit, or the tier retired the artifact.
    pub(crate) fn run_direct_tier_entry(
        &mut self,
        entry: &DirectTierEntry,
        parameters: &[Value],
    ) -> Option<(usize, quench_runtime::bytecode::Register, Value)> {
        let compiled = entry.compiled.upgrade()?;
        let value = direct_call(&compiled, parameters, &self.lanes.execution_interrupt)?;
        let (program, function) = entry.function;
        self.program_state
            .programs
            .record_js_jit_entry(program, function, true, entry.params);
        self.program_state
            .programs
            .record_js_jit_native_entry(program, function);
        Some((entry.return_pc, entry.return_register, value))
    }
}

#[quench_macros::ext(CompiledJsTierInline)]
impl Vm {
    /// Whether any compiled tier may run (`tier_may_run` of every tier), decided once per execution
    /// mode and memory policy rather than at every lane entry.
    #[inline]
    pub(crate) fn tiers_run_in_lanes(&mut self) -> bool {
        match self.lanes.lane_tiers_run {
            Some(run) => run,
            None => *self
                .lane_tiers_run
                .insert(self.tier_may_run(crate::compiled::admission::Tier::ANY)),
        }
    }

    /// Whether any of `tiers` runs: compiled execution under a memory policy
    /// that compiles them (`PolicyTiers::js_function_tiers`) and a JIT mode that allows one, in a build whose profiles do not count
    /// interpreted work exactly.
    #[inline]
    pub(crate) fn tier_may_run(&self, tiers: &[crate::compiled::admission::Tier]) -> bool {
        !cfg!(quench_profiled)
            && self.lanes.execution_mode.compiles()
            && tier_policy::tier_may_run(self.memory_policy(), tiers)
    }

    /// Entry obligations for a selected no-frame callee, before its first effect.
    #[inline(always)]
    pub(super) fn enter_guarded_call(&self) -> Option<quench_runtime::stack::GuestCallGuard> {
        let guard = quench_runtime::stack::GuestCallGuard::enter().ok()?;
        (!self
            .execution_interrupt
            .atomic_flag()
            .load(std::sync::atomic::Ordering::Relaxed))
        .then_some(guard)
    }
}
