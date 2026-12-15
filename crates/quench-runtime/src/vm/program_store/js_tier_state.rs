//! ProgramStore: js tier state.

use super::*;

impl ProgramStore {
    pub fn js_tier(&self, id: ProgramId, function: u32) -> Option<JsTierState> {
        self.entry(id)?.jit_tiers.js(function).cloned()
    }

    pub fn js_tier_ref(&self, id: ProgramId, function: u32) -> Option<&JsTierState> {
        self.entry(id)?.jit_tiers.js(function)
    }

    pub fn enable_js_lane_methods(&mut self) {
        // AArch64's lane-body tier is exact but slower than the interpreter on this corpus until
        // its bodies stop leaving mid-body (`ty2`/`raytrace` leaves at At(5)/At(16)/At(23)), so it
        // stays out of every mode there while the loop regions compile and run. Debt (TOD-1202).
        #[cfg(target_arch = "aarch64")]
        return;
        #[cfg(not(target_arch = "aarch64"))]
        {
            self.js_jit_lane_methods_enabled = true;
        }
    }

    #[quench_macros::test_visible]
    /// Set before loading a test program; general/OSR coverage then owns entry.
    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn disable_js_entry_specializations(&mut self) {
        self.js_entry_specializations_enabled = false;
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn js_entry_specializations_enabled(&self) -> bool {
        self.js_entry_specializations_enabled
    }

    pub fn js_jit_lane_methods_enabled(&self) -> bool {
        self.js_jit_lane_methods_enabled
    }

    #[inline]
    pub fn tiers(&self) -> &'static Tiers {
        self.tiers
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn hold_tiers(&mut self, tiers: &'static Tiers) {
        (self.tiers, self.js_jit_lane_methods_enabled) = (tiers, tiers.stress);
    }

    #[inline]
    pub fn tier_events(&self) -> &super::super::tier_events::TierEvents {
        &self.tier_events
    }

    #[inline]
    pub fn js_jit_diagnostics_enabled(&self) -> crate::trace::Diagnostics {
        crate::trace::Diagnostics::from(self.js_jit_diagnostics.is_some())
    }

    #[quench_macros::test_visible]
    /// Records the counters `QUENCH_TRACE=js-jit` enables, for a test to read.
    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn enable_js_jit_diagnostics(&mut self) {
        self.js_jit_diagnostics
            .get_or_insert_with(FxHashMap::default);
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn jit_mapped_bytes(&self) -> usize {
        self.jit_code_cache.mapped_bytes + self.jit_code_cache.baseline_mapped_bytes
    }
}
