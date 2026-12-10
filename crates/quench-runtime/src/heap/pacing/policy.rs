//! The memory policy a runtime selects at startup, and the environment mix that tunes it.

use super::*;

/// How a runtime trades memory for speed (TOD-167): one choice per runtime, made at startup
/// (`Runtime::set_memory_policy`), that selects the collection pacing table, whether the
/// host returns pages at collection boundaries (`Host::at_collection_boundary`),
/// whether and how the loop tier compiles (`PolicyTiers::loop_tier`), whether the
/// JavaScript function tiers compile (`PolicyTiers::js_function_tiers`), and how much IR a Wasm module's
/// compile workers hold at once (`WASM_COMPILE_INSTRUCTIONS_IN_FLIGHT`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MemoryPolicy {
    /// Fewer, larger collections, and pages stay resident across them (`THROUGHPUT_PACING`).
    /// The default: on the memory-first settings Quench lost 5 of the 8 V8-v7 benchmarks it
    /// wins on these (EarleyBoyer and RayTrace at 0.42x the best rival), and HTTP servers ran
    /// at about half their throughput.
    #[default]
    Throughput,
    /// The smallest peak RSS: frequent young collections and pages returned at every
    /// collection boundary (`MEMORY_FIRST_PACING`).
    MemoryFirst,
}

impl MemoryPolicy {
    /// Every policy, in declaration order (`self as usize` indexes it).
    pub const ALL: [Self; 2] = [Self::Throughput, Self::MemoryFirst];

    /// The policy's name in configuration (an embedder's environment variable or flag).
    #[inline]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Throughput => "throughput",
            Self::MemoryFirst => "memory-first",
        }
    }

    /// The policy `name` names, if any.
    #[inline]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|policy| policy.name() == name)
    }

    /// Whether the host returns the memory the process no longer needs resident (read-only
    /// pages, the allocator's free pages) at collection boundaries. Under throughput it does
    /// not: releasing them after every collection refaulted the run's hot code after each
    /// young one (EarleyBoyer, dynamic x86_64 production build, 2026-10-20: ~63K minor faults
    /// and ~0.11 s of system time per run against ~15K and ~0.035 s without; v2-web).
    #[inline]
    pub fn returns_pages_at_collections(self) -> bool {
        matches!(self, Self::MemoryFirst) || memory_mix_has("pages")
    }

    /// The policy's own pacing table.
    #[inline]
    pub(super) const fn table(self) -> GenerationalPacing {
        match self {
            Self::Throughput => THROUGHPUT_PACING,
            Self::MemoryFirst => MEMORY_FIRST_PACING,
        }
    }

    pub(in crate::heap) fn pacing(self) -> GenerationalPacing {
        let table = self.table();
        if self == Self::MemoryFirst {
            return table;
        }
        let first = MEMORY_FIRST_PACING;
        let mut mixed = table;
        if memory_mix_has("young") {
            mixed.young = first.young;
            mixed.minimum_young = first.minimum_young;
            mixed.maximum_young = first.maximum_young;
            mixed.surviving_young_factor = first.surviving_young_factor;
        }
        if memory_mix_has("young-max") {
            mixed.maximum_young = first.maximum_young;
        }
        if memory_mix_has("full") {
            mixed.old_growth = first.old_growth;
            mixed.old_sizing = first.old_sizing;
            mixed.minimum_old_growth = first.minimum_old_growth;
            mixed.allocation_cap = first.allocation_cap;
            mixed.minimum_allocation_cap = first.minimum_allocation_cap;
            mixed.maximum_cap_backoff = first.maximum_cap_backoff;
            mixed.survival_limit = first.survival_limit;
        }
        if memory_mix_has("aging") {
            mixed.promotion_age = first.promotion_age;
            mixed.promoted_garbage_aging = first.promoted_garbage_aging;
            mixed.aging_interval = first.aging_interval;
            mixed.ages_from_start = first.ages_from_start;
        }
        if memory_mix_has("external") {
            mixed.minimum_external_budget = first.minimum_external_budget;
        }
        mixed
    }
}

/// Whether `QUENCH_DEV=memory-mix=a+b` names the memory-first component `part` to take on top
/// of throughput (TOD-2055: which memory-first settings cost no performance).
#[inline]
pub fn memory_mix_has(part: &str) -> bool {
    crate::trace::Dev::MemoryMix
        .value()
        .is_some_and(|parts| parts.split('+').any(|named| named == part))
}
