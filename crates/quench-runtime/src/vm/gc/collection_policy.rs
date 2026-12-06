//! Garbage collection: collection policy.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(crate) fn set_memory_policy(&mut self, policy: crate::MemoryPolicy) {
        self.core.heap.set_memory_policy(policy);
        self.lanes.lane_tiers_run = None;
    }

    pub fn memory_policy(&self) -> crate::MemoryPolicy {
        self.core.heap.memory_policy()
    }

    #[quench_macros::test_visible]
    /// Run a named collection safepoint even when the allocation threshold has
    /// not been reached. Hosts and focused conformance tests use this boundary
    /// to validate root ownership and weak/finalization ordering without
    /// reaching into heap internals.
    pub(crate) fn collect_now(&mut self, program: &ResidualProgram) {
        self.collect_slow(program, true);
    }

    #[inline(always)]
    pub(crate) fn maybe_collect(&mut self, program: &ResidualProgram) {
        if !self.core.heap.should_collect() {
            return;
        }
        self.collect_due(program);
    }

    /// An allocation threshold passed: a collection, full when pacing says so.
    #[cold]
    #[inline(never)]
    pub(super) fn collect_due(&mut self, program: &ResidualProgram) {
        let full = self.core.heap.should_full_collect();
        self.collect_inner(program, full);
    }

    /// Recursion leaves one pooled frame per level it reached; a full collection keeps the few that
    /// ordinary call depth reuses, and later deeper calls allocate their own.
    pub(super) fn trim_frame_pool(&mut self) {
        self.call_stack
            .frame_pool
            .truncate(POOLED_FRAMES_KEPT_BY_FULL_COLLECTIONS);
        self.call_stack
            .frame_pool
            .shrink_to(POOLED_FRAMES_KEPT_BY_FULL_COLLECTIONS);
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn collect_slow(&mut self, program: &ResidualProgram, full: bool) {
        self.collect_inner(program, full);
    }
}
