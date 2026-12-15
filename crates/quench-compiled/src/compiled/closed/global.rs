//! The closed-world policy supplies the realm, file set and its roots to Emit.
use crate::compiled::object_slots::Emit;
use quench_runtime::staged::closed_world::{ClosedWorld, Stage};
use quench_runtime::staged::program_set::ProgramSet;

pub struct Global<'a, 'p> {
    pub stage: Stage,
    pub set: &'a ProgramSet<'p>,
    pub roots: &'a [u32],
}

impl Global<'_, '_> {
    pub fn specialize(self) -> Result<ClosedWorld, String> {
        Emit::closed_rows(self.stage, self.set, self.roots)
    }
}
