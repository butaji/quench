//! The JavaScript tier's entries: the compiled call a same-program caller makes, the direct entry of a
//! frameless activation, and the tier's inline predicates.

use super::*;
use quench_runtime::vm::program_store::JsTierState;

/// The `Return` a function ends at: its last record's PC and instruction, where it is one.
pub(super) fn final_return(function: &Function) -> Option<(usize, WideInstruction)> {
    let pc = function.code.len().checked_sub(1)?;
    let terminal = function.code.get(pc)?.as_wide();
    let returned = quench_runtime::staged::meaning::performed(terminal);
    quench_runtime::staged::meaning_facts::returned_register(returned.as_ref())
        .map(|_| (pc, terminal))
}

#[quench_macros::ext(CompiledVm4)]
impl Vm {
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
            || program_id != self.active.program
            || program.kind == quench_runtime::bytecode::ProgramKind::Wasm
        {
            return None;
        }
        let (programs, interrupt) = (&mut self.programs, &self.execution.interrupt);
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
        let JsTierState::Compiled(compiled) = self.programs.js_tier_ref(id, function)? else {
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
        let value = direct_call(&compiled, parameters, &self.execution.interrupt)?;
        let (program, function) = entry.function;
        self.programs
            .record_js_jit_entry(program, function, true, entry.params);
        self.programs.record_js_jit_native_entry(program, function);
        Some((entry.return_pc, entry.return_register, value))
    }
}

#[quench_macros::ext(CompiledJsTierInline)]
impl Vm {
    /// Whether any compiled tier may run (`tier_may_run` of every tier), decided once per execution
    /// mode and memory policy rather than at every lane entry.
    #[inline]
    pub(crate) fn tiers_run_in_lanes(&mut self) -> bool {
        match self.lane.tiers_run {
            Some(run) => run,
            None => *self
                .lane
                .tiers_run
                .insert(self.tier_may_run(crate::compiled::admission::Tier::ANY)),
        }
    }

    /// Whether any of `tiers` runs: compiled execution under a memory policy
    /// that compiles them (`PolicyTiers::js_function_tiers`) and a JIT mode that allows one, in a build whose profiles do not count
    /// interpreted work exactly.
    #[inline]
    pub(crate) fn tier_may_run(&self, tiers: &[crate::compiled::admission::Tier]) -> bool {
        cfg!(feature = "jit")
            && !cfg!(quench_profiled)
            && self.execution.mode.compiles()
            && tier_policy::tier_may_run(self.memory_policy(), tiers)
    }
}
