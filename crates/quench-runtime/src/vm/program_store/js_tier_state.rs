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

    /// Takes the next warming-entry tick (`body_tier_in_lane`): one per entry a warming body
    /// counts, which a function entered rarely but for long reads to specialize early.
    #[inline]
    pub(in crate::vm) fn warming_tick(&self) -> u32 {
        let tick = self.warming_ticks.get().wrapping_add(1);
        self.warming_ticks.set(tick);
        tick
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
    pub fn js_jit_diagnostics_enabled(&self) -> bool {
        self.js_jit_diagnostics.is_some()
    }

    #[quench_macros::test_visible]
    /// Records the counters `QUENCH_TRACE=js-jit` enables, for a test to read.
    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn enable_js_jit_diagnostics(&mut self) {
        self.js_jit_diagnostics
            .get_or_insert_with(FxHashMap::default);
    }

    pub fn install_js_tier(
        &mut self,
        id: ProgramId,
        function: u32,
        compiled: Option<Rc<crate::vm::engine_types::CompiledJsFunction>>,
    ) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        if entry.jit_tiers.is_wasm() {
            return false;
        }
        let compiled = compiled.filter(|compiled| {
            self.jit_code_cache
                .retain(JitArtifactKind::JsFunction, compiled.mapped_bytes())
        });
        if let Some(entry) = self.entry_mut(id) {
            let tier = compiled.map_or(JsTierState::Unsupported, JsTierState::Compiled);
            if let Some(state) = entry.jit_tiers.js_mut(function) {
                *state = tier;
            } else {
                entry.jit_tiers.js_insert(function, tier);
            }
        }
        self.js_tier(id, function)
            .is_some_and(|tier| matches!(tier, JsTierState::Compiled(_)))
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn js_jit_tracked_function_count(&self) -> usize {
        self.js_jit_tracked_functions
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(in crate::vm) fn js_jit_tracking_exhaustion_count(&self) -> u64 {
        self.js_jit_tracking_exhaustions
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn jit_mapped_bytes(&self) -> usize {
        self.jit_code_cache.mapped_bytes + self.jit_code_cache.baseline_mapped_bytes
    }
}
