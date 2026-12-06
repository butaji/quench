//! Lane plan reporting: the lane plans and program plans a run reports.

use super::*;

#[quench_macros::ext(DispatchFastVm3)]
impl Vm {
    /// Prints every loaded function's lane view, derived afresh from its bytecode (no loop
    /// tier), when `QUENCH_TRACE=bytecode=lanes` is set: per record `LANEPLAN program function pc
    /// width handler settled | instruction`, handlers as run-time addresses (symbolized against
    /// the binary's symbol table, less the anchor's bias), `settled`
    /// the handler the stored view holds after the run (`-` where no run derived one).
    #[cfg(feature = "jit")]
    pub(crate) fn report_lane_plan(&mut self) {
        if quench_runtime::trace::Channel::Bytecode.value()
            != Some(quench_runtime::vm::inspection::LANE_PLAN)
        {
            return;
        }
        let stubs = self.first_call_chunk_stubs();
        eprintln!("LANEPLAN-ANCHOR {:x}", plan_anchor_in_lane as fn() as usize);
        self.compile_stub_chunks(stubs);
        for index in 0..self.program_state.programs.len() {
            self.report_program_plans(index);
        }
    }

    /// The functions of every program that defer their compilation (`CallFirstChunk`), with their
    /// programs; compiles nothing, though it releases each program's compiled chunks as the report
    /// reads them.
    #[cfg(feature = "jit")]
    fn first_call_chunk_stubs(&mut self) -> Vec<(std::rc::Rc<ResidualProgram>, ProgramId, u32)> {
        let mut stubs = Vec::new();
        for index in 0..self.program_state.programs.len() {
            let Some(residual) = self
                .program_state
                .programs
                .get(ProgramId::from_raw(index as u32))
            else {
                continue;
            };
            residual.compile_released();
            for function in 0..residual.functions.len() as u32 {
                if residual
                    .function_get(function as usize)
                    .is_some_and(defers_first_call)
                {
                    stubs.push((
                        residual.clone(),
                        ProgramId::from_raw(index as u32),
                        function,
                    ));
                }
            }
        }
        stubs
    }

    /// Compile each deferred function's chunk now, as its first call would, so the plan holds its body.
    #[cfg(feature = "jit")]
    fn compile_stub_chunks(&mut self, stubs: Vec<(std::rc::Rc<ResidualProgram>, ProgramId, u32)>) {
        for (residual, id, function) in stubs {
            if let Ok(FunctionKind::User(chunk, body)) =
                self.compile_first_chunk(&residual, (id, function))
            {
                eprintln!(
                    "LANEPLAN-CHUNK {} {function} {} {body}",
                    id.raw(),
                    chunk.raw()
                );
            }
        }
    }

    /// The plans of each function of the program at `index`, reported one line per record (`LANEPLAN`).
    #[cfg(feature = "jit")]
    fn report_program_plans(&mut self, index: usize) {
        let id = ProgramId::from_raw(index as u32);
        let Some(residual) = self.program_state.programs.get(id) else {
            return;
        };
        residual.compile_released();
        for function in 0..residual.functions.len() as u32 {
            let Some(code) = residual.function_get(function as usize) else {
                continue;
            };
            let name = code
                .name
                .map_or("<anonymous>", |atom| residual.atoms[atom as usize].as_ref());
            let Some((fresh, settled)) = self.planned_lane_view(id, function) else {
                continue;
            };
            eprintln!("LANEPLAN-FUNCTION {index} {function} {name}");
            for (pc, instruction) in code.instructions().enumerate() {
                report_lane_record(index, function, pc, &fresh, settled, instruction.text());
            }
        }
    }

    /// The lane view a function's plan derives afresh from its bytecode, with the view the stored
    /// one settled to after a run (`None` where no run derived one).
    #[cfg(feature = "jit")]
    fn planned_lane_view(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<(
        quench_runtime::vm::engine_types::LaneView,
        Option<&quench_runtime::vm::engine_types::LaneView>,
    )> {
        let proper_tail_calls = self.core.host.proper_tail_calls();
        self.program_state.programs.plan_lane_view(
            id,
            function,
            |code, constants, kind, live, sites| {
                derive_lane_view(
                    function,
                    code,
                    constants,
                    self.heap_reads(),
                    kind,
                    live,
                    sites,
                    crate::compiled::admission::record_plan(false),
                    false,
                    proper_tail_calls,
                    self.program_state.programs.tiers(),
                )
            },
        )
    }
}

/// Whether a function's body holds an instruction that defers its compilation to its first call.
#[cfg(feature = "jit")]
fn defers_first_call(code: &quench_runtime::bytecode::Function) -> bool {
    code.instructions().any(|instruction| {
        instruction
            .op()
            .traits()
            .has(quench_runtime::bytecode::Traits::FIRST_CALL_CHUNK)
    })
}

/// Print one `LANEPLAN` record: the handler of the fresh view at `pc` and of the settled one.
#[cfg(feature = "jit")]
fn report_lane_record(
    index: usize,
    function: u32,
    pc: usize,
    fresh: &quench_runtime::vm::engine_types::LaneView,
    settled: Option<&quench_runtime::vm::engine_types::LaneView>,
    text: impl std::fmt::Display,
) {
    // SAFETY: `pc` names a record of each view (both derived from `code`); no
    // lane runs while the report reads them.
    let handler = unsafe { (*fresh.records[pc].get()).handler };
    let settled = settled.map_or_else(
        || "-".to_owned(),
        |view| format!("{:x}", unsafe { (*view.records[pc].get()).handler }.addr()),
    );
    eprintln!(
        "LANEPLAN {index} {function} {pc} {:x} {settled} | {text}",
        handler.addr(),
    ); // merge: HEAD-only fused_width column dropped.
}
