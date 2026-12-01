//! The callees a loop's kept constructions build by, which its entry tests once.

use super::*;

impl Lowering<'_, '_> {
    /// The distinct callees the constructions the loop `header..=end` makes by their plans, in order.
    pub(super) fn construct_callees(
        &self,
        header: usize,
        end: usize,
    ) -> smallvec::SmallVec<[PlanCallee; 2]> {
        let mut callees = smallvec::SmallVec::<[PlanCallee; 2]>::new();
        for pc in header..=end {
            let Some(plan) = self.virtual_construct_plan(pc, self.inputs.unit.instructions[pc])
            else {
                continue;
            };
            if !callees.contains(&plan.callee) {
                callees.push(plan.callee);
            }
        }
        callees
    }
}
