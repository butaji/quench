//! ProgramStore: js jit call sites.

use super::*;

impl ProgramStore {
    #[quench_macros::test_visible]
    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn js_jit_field_cache_probes(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<u64> {
        self.js_jit_diagnostics
            .as_ref()?
            .get(&(id.raw(), function))
            .map(|counters| counters.field_cache_probes)
    }

    pub fn note_js_jit_dataview_float64(&mut self, setter: bool) {
        if self.js_jit_diagnostics.is_none() {
            return;
        }
        if setter {
            self.js_jit_dataview_float64_set_entries += 1;
        } else {
            self.js_jit_dataview_float64_get_entries += 1;
        }
    }

    #[cfg(feature = "native-execution")]
    pub fn record_js_jit_field_cache_probe(
        &mut self,
        id: ProgramId,
        function: u32,
        cache_site: u16,
        hit: bool,
    ) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.field_cache_probes = counters.field_cache_probes.saturating_add(1);
            counters.field_cache_hits = counters.field_cache_hits.saturating_add(u64::from(hit));
            let site = grown_slot(&mut counters.field_cache_sites, usize::from(cache_site));
            site.0 = site.0.saturating_add(1);
            site.1 = site.1.saturating_add(u64::from(hit));
        }
    }

    #[cfg(feature = "native-execution")]
    pub fn record_js_jit_field_store_cache_probe(
        &mut self,
        id: ProgramId,
        function: u32,
        hit: bool,
    ) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.field_store_cache_probes = counters.field_store_cache_probes.saturating_add(1);
            counters.field_store_cache_hits = counters
                .field_store_cache_hits
                .saturating_add(u64::from(hit));
        }
    }

    /// Count call instructions handled by a compiled function's VM islands.
    /// Rows are bounded by that function's static Call/CallArray PCs and only
    /// exist when the opt-in diagnostics map has been allocated.
    #[cfg(feature = "native-execution")]
    pub fn record_js_jit_call_site(
        &mut self,
        id: ProgramId,
        function: u32,
        pc: usize,
        opcode: crate::bytecode::Op,
        direct_target: Option<(u32, u32)>,
        outcome: JsJitCallOutcome,
        sampled_call_ns: Option<u64>,
    ) {
        let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        else {
            return;
        };
        let Ok(pc) = u32::try_from(pc) else {
            return;
        };
        let site = call_site_row(&mut counters.call_sites, pc, opcode as u16);
        site.attempts = site.attempts.saturating_add(1);
        site.note_target(direct_target);
        let outcome_count = &mut site.outcomes[outcome as usize];
        *outcome_count = outcome_count.saturating_add(1);
        if let Some(elapsed_ns) = sampled_call_ns {
            site.sampled_calls = site.sampled_calls.saturating_add(1);
            let outcome_elapsed = &mut site.sampled_call_ns[outcome as usize];
            *outcome_elapsed = outcome_elapsed.saturating_add(elapsed_ns);
        }
    }

    /// Sample the first call and then one in each interval at a static call site.
    /// The attempt count is advanced by `record_js_jit_call_site` after the call.
    #[cfg(feature = "native-execution")]
    pub fn should_sample_js_jit_call_site(
        &self,
        id: ProgramId,
        function: u32,
        pc: usize,
        opcode: crate::bytecode::Op,
    ) -> bool {
        let Some(counters) = self
            .js_jit_diagnostics
            .as_ref()
            .and_then(|diagnostics| diagnostics.get(&(id.raw(), function)))
        else {
            return false;
        };
        let Ok(pc) = u32::try_from(pc) else {
            return false;
        };
        let key = (pc, opcode as u16);
        let attempts = match counters
            .call_sites
            .binary_search_by_key(&key, |site| (site.pc, site.opcode))
        {
            Ok(index) => counters.call_sites[index].attempts,
            Err(_) => 0,
        };
        attempts % JS_JIT_CALL_DIAGNOSTIC_SAMPLE_INTERVAL == 0
    }

    #[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
    pub(in crate::vm) fn js_jit_call_site_counts(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<Vec<JsJitCallSiteCountRow>> {
        self.js_jit_diagnostics
            .as_ref()?
            .get(&(id.raw(), function))
            .map(|counters| {
                counters
                    .call_sites
                    .iter()
                    .map(call_site_count_row)
                    .collect()
            })
    }

    pub fn record_js_jit_fallback_entry(&mut self, id: ProgramId, function: u32) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.fallback_entries = counters.fallback_entries.saturating_add(1);
        }
    }

    pub(in crate::vm) fn record_js_jit_interpreter_completion(
        &mut self,
        id: ProgramId,
        function: u32,
        inclusive_ns: u64,
    ) {
        if let Some(counters) = self
            .js_jit_diagnostics
            .as_mut()
            .and_then(|diagnostics| diagnostics.get_mut(&(id.raw(), function)))
        {
            counters.interpreter_completions = counters.interpreter_completions.saturating_add(1);
            counters.interpreter_inclusive_ns = counters
                .interpreter_inclusive_ns
                .saturating_add(inclusive_ns);
        }
    }
}

/// One call site as the diagnostics probe reports it: `pc`, `opcode`, attempts, outcomes,
/// direct target, its call counts, sampled calls and sampled nanoseconds.
#[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
type JsJitCallSiteCountRow = (
    u32,
    u16,
    u64,
    [u64; JsJitCallOutcome::COUNT],
    Option<(u32, u32)>,
    u64,
    u64,
    u64,
    u64,
    [u64; JsJitCallOutcome::COUNT],
);

#[cfg(any(all(test, not(quench_profiled)), feature = "test-support"))]
fn call_site_count_row(site: &JsJitCallSiteCounters) -> JsJitCallSiteCountRow {
    (
        site.pc,
        site.opcode,
        site.attempts,
        site.outcomes,
        site.direct_target,
        site.direct_target_calls,
        site.alternate_target_calls,
        site.other_target_calls,
        site.sampled_calls,
        site.sampled_call_ns,
    )
}

/// The row for `(pc, opcode)`, inserted in key order the first time it is counted.
#[cfg(feature = "native-execution")]
fn call_site_row(
    call_sites: &mut Vec<JsJitCallSiteCounters>,
    pc: u32,
    opcode: u16,
) -> &mut JsJitCallSiteCounters {
    let index = match call_sites.binary_search_by_key(&(pc, opcode), |site| (site.pc, site.opcode))
    {
        Ok(index) => index,
        Err(index) => {
            call_sites.insert(
                index,
                JsJitCallSiteCounters {
                    pc,
                    opcode,
                    ..JsJitCallSiteCounters::default()
                },
            );
            index
        }
    };
    &mut call_sites[index]
}
