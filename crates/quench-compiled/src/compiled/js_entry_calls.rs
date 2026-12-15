//! The JavaScript tier's inline predicates.

use super::*;

#[quench_macros::ext(CompiledJsTierInline)]
impl Vm {
    /// Whether any of `tiers` runs: compiled execution under a memory policy
    /// that compiles them (`PolicyTiers::js_function_tiers`) and a JIT mode that allows one, in a build whose profiles do not count
    /// interpreted work exactly.
    #[inline]
    pub fn tier_may_run(&self, tiers: &[crate::compiled::admission::Tier]) -> bool {
        cfg!(feature = "jit")
            && !cfg!(quench_profiled)
            && self.execution.compiles()
            && tier_policy::tier_may_run(self.memory_policy(), tiers)
    }
}
