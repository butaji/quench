//! Counters a compiled program keeps for its entries and reference calls: the tiers note each native and direct entry, and the diagnostics and tests read them back.

use super::*;

#[quench_macros::ext(CompiledProgramOps1)]
impl CompiledProgram {
    #[cfg(feature = "test-support")]
    pub fn emscripten_memcpy_fast_path_hits(&self) -> u64 {
        self.diagnostics
            .as_ref()
            .map_or(0, |stats| stats.emscripten_memcpy_fast_path_hits.get())
    }

    pub(super) fn note_direct_reference_entry(&self, function: usize) -> bool {
        let native_entry_should_sample = self.note_native_entry(function);
        #[cfg(feature = "test-support")]
        if let Some(function) = self.function(function) {
            function
                .direct_reference_entries
                .set(function.direct_reference_entries.get().saturating_add(1));
        }
        native_entry_should_sample
    }

    pub(super) fn note_native_entry(&self, function: usize) -> bool {
        let native_entry_should_sample = if let Some(stats) = &self.diagnostics
            && let Some(entries) = stats.native_entry_requests.get(function)
        {
            let entry_count = entries.get().saturating_add(1);
            entries.set(entry_count);
            native_entry_sample_due(entry_count)
        } else {
            false
        };
        #[cfg(feature = "test-support")]
        if let Some(function) = self.function(function) {
            function
                .native_entries
                .set(function.native_entries.get().saturating_add(1));
        }
        native_entry_should_sample
    }

    pub(super) fn finish_native_entry_sample(&self, function: usize, started: std::time::Instant) {
        let stats = self
            .diagnostics
            .as_ref()
            .expect("sampled entries require JIT diagnostics");
        let (Some(samples), Some(sampled_ns)) = (
            stats.native_entry_samples.get(function),
            stats.native_entry_sampled_ns.get(function),
        ) else {
            unreachable!("sampled function is present in diagnostic function tables");
        };
        let elapsed_ns = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
        samples.set(samples.get().saturating_add(1));
        sampled_ns.set(sampled_ns.get().saturating_add(elapsed_ns));
    }

    #[cfg(feature = "test-support")]
    pub fn reference_call_site_counts(&self) -> Option<Vec<(usize, usize, u64, u64, u64)>> {
        Some(
            self.diagnostics
                .as_ref()?
                .reference_call_sites
                .iter()
                .map(|site| {
                    let counts = site.counts.get();
                    (
                        site.function,
                        site.pc,
                        counts.total,
                        counts.native,
                        counts.fallback,
                    )
                })
                .collect(),
        )
    }

    #[cfg(feature = "test-support")]
    pub fn reference_call_target_counts(
        &self,
    ) -> Option<Vec<(usize, usize, usize, u64, u64, u64)>> {
        Some(
            self.diagnostics
                .as_ref()?
                .reference_call_sites
                .iter()
                .flat_map(|site| {
                    site.targets
                        .borrow()
                        .iter()
                        .map(|target| {
                            (
                                site.function,
                                site.pc,
                                target.function,
                                target.total,
                                target.native,
                                target.same_artifact_native,
                            )
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        )
    }

    #[cfg(feature = "test-support")]
    pub fn same_artifact_direct_reference_hits(&self) -> Option<u64> {
        Some(
            self.diagnostics
                .as_ref()?
                .reference_call_sites
                .iter()
                .map(|site| site.counts.get().same_artifact_direct)
                .fold(0u64, u64::saturating_add),
        )
    }

    #[cfg(feature = "test-support")]
    pub fn native_entries(&self, function: usize) -> Option<u64> {
        self.function(function)
            .map(|function| function.native_entries.get())
    }

    #[cfg(feature = "test-support")]
    pub fn direct_reference_entries(&self, function: usize) -> Option<u64> {
        self.function(function)
            .map(|function| function.direct_reference_entries.get())
    }
}
