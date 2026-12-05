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
        // A function whose load deferred its compilation (`CallFirstChunk`) compiles its chunk
        // now, as its first call would, so the plan holds its body.
        let mut stubs = Vec::new();
        for index in 0..self.programs.len() {
            let Some(residual) = self.programs.get(ProgramId::from_raw(index as u32)) else {
                continue;
            };
            residual.compile_released();
            for function in 0..residual.functions.len() as u32 {
                if residual
                    .function_get(function as usize)
                    .is_some_and(|code| {
                        code.instructions().any(|instruction| {
                            instruction
                                .op()
                                .traits()
                                .has(quench_runtime::bytecode::Traits::FIRST_CALL_CHUNK)
                        })
                    })
                {
                    stubs.push((
                        residual.clone(),
                        ProgramId::from_raw(index as u32),
                        function,
                    ));
                }
            }
        }
        eprintln!("LANEPLAN-ANCHOR {:x}", plan_anchor_in_lane as fn() as usize);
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
        for index in 0..self.programs.len() {
            self.report_program_plans(index);
        }
    }

    /// The plans of each function of the program at `index`, reported one line per record (`LANEPLAN`).
    #[cfg(feature = "jit")]
    fn report_program_plans(&mut self, index: usize) {
        let id = ProgramId::from_raw(index as u32);
        let Some(residual) = self.programs.get(id) else {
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
            let proper_tail_calls = self.host.proper_tail_calls();
            let plan =
                self.programs
                    .plan_lane_view(id, function, |code, constants, kind, live, sites| {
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
                            self.programs.tiers(),
                        )
                    });
            let Some((fresh, settled)) = plan else {
                continue;
            };
            eprintln!("LANEPLAN-FUNCTION {index} {function} {name}");
            for (pc, instruction) in code.instructions().enumerate() {
                // SAFETY: `pc` names a record of each view (both derived from `code`); no
                // lane runs while the report reads them.
                let handler = unsafe { (*fresh.records[pc].get()).handler };
                let settled = settled.map_or_else(
                    || "-".to_owned(),
                    |view| format!("{:x}", unsafe { (*view.records[pc].get()).handler }.addr()),
                );
                eprintln!(
                    "LANEPLAN {index} {function} {pc} {:x} {settled} | {}",
                    handler.addr(),
                    instruction.text()
                ); // merge: HEAD-only fused_width column dropped.
            }
        }
    }
}
