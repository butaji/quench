//! One instruction's step of the demand a register's uses make, walking back from a block entry.

use super::*;

impl Lowering<'_, '_> {
    /// The demand `demand` carries past the instruction at `at` for `register`, and whether the
    /// instruction defines `register`.
    pub(super) fn step_demand(
        &self,
        at: usize,
        instruction: WideInstruction,
        register: usize,
        demand: Demand,
    ) -> (Demand, bool) {
        let (uses, defs) = transfer(
            instruction,
            self.inputs.program,
            &self.inputs.program.field_sites,
            &self.inputs.program.superinstructions,
        );
        let after = || self.demand_from(at + 1, usize::from(instruction.result_register()));
        let demand = demand.union(reads(
            self.inputs.unit,
            at,
            instruction,
            uses.contains(register),
            register,
            (&|pc, register| self.is_live(pc, register), &after),
        ));
        (demand, defs.contains(register))
    }
}
