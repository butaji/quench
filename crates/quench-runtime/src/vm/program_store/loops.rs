//! A lane return asks the caller's installed record for the same loop
//! fact that decides whether to expand its interpreter instructions.
use super::{ProgramId, ProgramStore};

impl ProgramStore {
    pub fn function_loops(&self, id: ProgramId, function: u32) -> bool {
        self.entry_in_lane(id)
            .and_then(|entry| entry.residual.function_get(function as usize))
            .is_some_and(crate::bytecode::Function::dispatch_loops)
    }
}
