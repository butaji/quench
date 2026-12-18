//! Returning to a packed caller never promotes it ahead of its own back edges.
use super::ProgramId;
use crate::bytecode::LoopDemand;

impl crate::vm::Vm {
    pub fn eager_caller_loop(&self, id: ProgramId, function: u32) -> bool {
        let Some(program) = self.programs.residual(id) else {
            return false;
        };
        self.execution.loop_demand(program.kind) == LoopDemand::AtEntry
            && program
                .function_get(function as usize)
                .is_some_and(crate::bytecode::Function::dispatch_loops)
    }
}
