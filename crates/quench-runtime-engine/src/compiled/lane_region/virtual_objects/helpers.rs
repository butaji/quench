use super::*;

impl Lowering<'_, '_> {
    /// The construction plan that the VM holds for the instruction at `pc`, by its origin.
    pub(super) fn construct_plan_at(&self, pc: usize) -> Option<ScalarConstructPlan> {
        let plans = self.inputs.vm.construct_plans?;
        let (function, at) = match self.inputs.unit.origins.get(pc).copied()? {
            super::super::lane_unit::Origin::Caller(record) => (self.inputs.function_id, record),
            super::super::lane_unit::Origin::Inlined { frame, pc } => {
                (self.inputs.unit.frames[frame].target.function, pc)
            }
        };
        plans(function, at)
    }

    /// Whether the instruction at `pc` ends its block. The register must be read as an object by nothing before its
    /// first field read: a construction whose result is live into its own next instruction as anything else allocates
    /// there anyway. A construction that ends its block (`inner = new P(..)` as a branch's last instruction) would carry
    /// the kept receiver into a join, where no state keeps it.
    pub(super) fn ends_block(&self, pc: usize) -> bool {
        self.analysis
            .blocks
            .get(pc + 1)
            .is_some_and(Option::is_some)
    }
}
