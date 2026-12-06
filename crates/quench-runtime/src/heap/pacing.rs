//! When to collect, and whether a collection is minor or full.
//!
//! Survivors of a full collection, and of as many minor ones as the promotion age counts
//! (`PromotionAge`), stay marked (old). A minor collection traces roots and the old owners
//! the write barriers logged or that point at what stays young, and sweeps only unmarked
//! (young) cells and records, so its cost follows survivors and garbage rather than the old
//! heap. A full collection clears the marks and traces everything. Allocation is charged in
//! weight: one per cell or record plus one per `PAYLOAD_BYTES_PER_ALLOCATION` of payload
//! (`Cell::payload_bytes`), recounted from the survivors by every full sweep. Survival
//! compares live weight with allocated weight, so payload growth of old arrays is not
//! mistaken for young cells surviving. Budgets stay
//! proportional to live cells and records: memory the weight does not see (compiled
//! code, the property arena) is held by cells, and sizing budgets by live weight let it
//! grow (web-ssr: 123 -> 307 MB).

/// `numerator / denominator` of a live count, without overflow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ratio {
    pub(super) numerator: usize,
    pub(super) denominator: usize,
}

impl Ratio {
    pub(super) const fn new(numerator: usize, denominator: usize) -> Self {
        assert!(denominator > 0);
        Self {
            numerator,
            denominator,
        }
    }

    pub(super) fn of(self, live: usize) -> usize {
        let whole = live / self.denominator;
        let remainder = live % self.denominator;
        whole
            .saturating_mul(self.numerator)
            .saturating_add(remainder.saturating_mul(self.numerator) / self.denominator)
    }
}

/// The one authority for collection pacing.
#[derive(Clone, Copy, Debug)]
pub(super) struct GenerationalPacing {
    /// Allocation weight between collections, as a share of the live count.
    pub(super) young: Ratio,
    /// The smallest allocation weight between collections, whatever survived.
    pub(super) minimum_young: usize,
    pub(super) maximum_young: usize,
    /// Smoothed young survival, in `SURVIVAL_SCALE` parts, from which the young budget is
    /// `surviving_young_factor` times larger (`surviving_young_budget`): where much of each
    /// young generation survives a collection, much of it is short-lived data that a later
    /// collection would find dead, and each minor collection marks it all.
    pub(super) surviving_young_from: u32,
    pub(super) surviving_young_factor: usize,
    /// Growth of the live set between two full collections, as a share of what the earlier
    /// kept, within which the live set counts as steady (`PacingState::steady`). Only a steady
    /// heap's young budget widens: a heap still growing, as while a program loads its
    /// modules, keeps what its minor collections promote, and a wider budget only raised its
    /// peak (npm top-300: +5-16 MB on the heaviest rows with the factor alone).
    pub(super) steady_live_growth: Ratio,
    /// Growth of the old generation since the last full collection, as a share of what that
    /// collection kept, that makes the next collection full: the heap's `old_sizing` (`sized`).
    pub(super) old_growth: Ratio,
    /// Bounds and adaptation of `old_growth` and `allocation_cap` (`OldGenerationSizing`).
    pub(super) old_sizing: OldGenerationSizing,
    /// The smallest old growth that makes the next collection full.
    pub(super) minimum_old_growth: usize,
    /// Allocation weight since the last full collection, as a share of what it kept, after
    /// which a collection is full whatever the old generation did: shape, program and
    /// property-arena compaction run only on full collections.
    pub(super) allocation_cap: Ratio,
    pub(super) minimum_allocation_cap: usize,
    /// The share of its expected live weight a full collection must reclaim to count as
    /// productive. After an unproductive one the allocation cap doubles, up to
    /// `maximum_cap_backoff` times; a productive one restores it (`PacingState::cap_backoff`).
    pub(super) productive_full: Ratio,
    pub(super) maximum_cap_backoff: u32,
    /// Smoothed young survival, in `SURVIVAL_SCALE` parts, above which minor collections
    /// stop paying: they would mark nearly everything they were meant to skip. The heap
    /// then collects fully, with the old sizing's headroom between collections.
    pub(super) survival_limit: u32,
    /// Full collections between minor collections that probe survival again.
    pub(super) probe_interval: u32,
    /// Growth of live weight (cells, records and payload) since the last full collection, as
    /// a share of what it kept, that makes the next collection full; zero disables it.
    pub(super) weight_growth: Ratio,
    /// Backing-store bytes (ArrayBuffer contents) allocated since the last collection that
    /// make the next one due, at least; the budget grows to the live external bytes a
    /// collection leaves (`Heap::charge_external_growth`). Buffers die only with their cells,
    /// so streaming code that drops one buffer per chunk retains every chunk until a
    /// collection, and this bounds that garbage.
    pub(super) minimum_external_budget: usize,
    /// The fewest bytes of reclaimable programs that make the next collection full
    /// (`program_growth_reached`).
    pub(super) minimum_program_growth: usize,
    /// Growth of the property arena's held values since the last full collection, as a share
    /// of what it left, that makes the next collection full, and its floor in values
    /// (`arena_growth_reached`).
    pub(super) arena_growth: Ratio,
    pub(super) minimum_arena_growth: usize,
    /// The minor collections a young cell or record survives before it is old
    /// (`PromotionAge`), unless promotions are dying old (`promoted_garbage_aging`).
    pub(super) promotion_age: PromotionAge,
    /// The share of the weight minor collections promoted since the last full collection that
    /// a full collection must find dead for minors to promote at `PromotionAge::OLDEST`
    /// instead (`PacingState::promotion_age`): objects that outlive one young collection and
    /// die soon after, as a server's in-flight requests do. Zero disables it.
    pub(super) promoted_garbage_aging: Ratio,
    /// Full collections after aging was turned off, for freeing too few of the survivors it
    /// aged, before promotions dying old may turn it on again. Aging stays on while it frees
    /// what it ages (`AGED_DEATH_TO_KEEP_AGING`): with it on, little that minors promote dies
    /// old, so the promoted-garbage share would turn it off exactly where it works.
    pub(super) aging_interval: u32,
    /// Whether minors age from the first collection, before any full collection has measured
    /// promotions dying old: the first aged-death measurement then keeps or ends it.
    pub(super) ages_from_start: bool,
}

/// How many minor collections a young cell or record survives before it is promoted (old,
/// traced and swept again only by a full collection). Promoting on the first survival frees
/// nothing that dies soon after it, as a server's request objects or a parser's short-lived
/// lists do, until a full collection; the second survival lets one more minor collection
/// find them dead. A young survivor's age is one aged bit beside its mark bit (`Heap::aged`,
/// the record blocks' `aged` words), so the oldest age is `PromotionAge::OLDEST`.
///
/// Under `Second` the survival pacing measures (`GenerationalPacing::plan`) is net: live
/// weight after a minor collection counts this collection's first survivors, less the aged
/// survivors of the previous one that died since. Under `First`, nothing survives young, and
/// it is first survival exactly, as before ages existed.
#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PromotionAge {
    /// Every minor survivor is promoted: no cell or record is young after a collection.
    First = 1,
    /// A first-time survivor stays young (aged); an aged survivor is promoted.
    Second = 2,
}

impl PromotionAge {
    /// Every age, youngest first.
    #[quench_macros::test_visible]
    pub(crate) const ALL: [Self; 2] = [Self::First, Self::Second];
    /// The most minor collections any policy lets an object survive young.
    #[quench_macros::test_visible]
    pub(crate) const OLDEST: Self = Self::ALL[Self::ALL.len() - 1];

    /// The minor collections a survivor needs to become old.
    #[quench_macros::test_visible]
    pub(crate) const fn minors(self) -> u8 {
        self as u8
    }

    /// Whether a first-time minor survivor stays young, aged.
    pub(crate) const fn ages(self) -> bool {
        matches!(self, Self::Second)
    }
}

/// Memory-first promotes on the first survived minor collection: the second was neutral on its
/// peaks (V8-v7 and five JetStream rows within +-3% max RSS, gc-tuning build, x86_64 4 vCPU,
/// 2026-10-28), so it would only add the second trace of every survivor.
const MEMORY_FIRST_PROMOTION_AGE: PromotionAge = PromotionAge::First;
/// Throughput promotes on the first survived minor collection, and on the second while full
/// collections find promotions dying old (`THROUGHPUT_PROMOTED_GARBAGE_AGING`). Always the
/// second, a server's request objects, which outlive one young collection and die before the
/// next, were freed by minor collections (web's tput.sh, 500 connections, final VmHWM,
/// gc-tuning build of v2-web 191db23f3b with v2-gc 9cfcb96743, x86_64 4 vCPU, 2026-10-28,
/// 3 rounds, medians: fastify 39.6 -> 37.8 MB, hono 42.8 -> 39.1 MB; with
/// `THROUGHPUT_MAXIMUM_YOUNG` at 2^20, 37.2 and 33.4 MB, Bun 50-52 and 37-40), but cost V8-v7
/// EarleyBoyer 10.2% and Splay 1.5% of instructions (v2-cloud-c, fixed-work callgrind, all
/// threads), three fifths of it rebuilding the remembered sets (`Heap::remember_young_edges`)
/// and the rest the second trace. Aging only while it frees what it ages, carrying the old
/// owners a minor logged to the next instead of rebuilding remembered sets
/// (`Heap::carried_owners`), and turned on by consecutive fulls
/// (`FULLS_FINDING_PROMOTED_GARBAGE_TO_AGE`), keeps both (gc-tuning build of v2-gc-adaptive-aging
/// d56fb2f5d5, x86_64 4 vCPU, 2026-10-29): final VmHWM at 500 connections, 3 rounds, medians,
/// fastify 34.1 MB against 35.8 never aging and 34.1 always, hono 35.7 against 38.5 and 35.1;
/// EarleyBoyer's long run 14.06G instructions against 14.05G never and 14.70G always, and
/// fixed-work EarleyBoyer -0.7%, +0.2% and +0.6% against never at three lengths.
const THROUGHPUT_PROMOTION_AGE: PromotionAge = PromotionAge::First;
/// The share of what minors promoted that a full collection must find dead to promote at the
/// second survival: half, so most promotions were garbage held to the full collection.
const THROUGHPUT_PROMOTED_GARBAGE_AGING: Ratio = Ratio::new(1, 2);
/// Full collections after aging was turned off before it may turn on again.
const THROUGHPUT_AGING_INTERVAL: u32 = 4;
/// Throughput ages from its first collection (`GenerationalPacing::ages_from_start`): a
/// fresh server's first request burst otherwise promoted its in-flight requests until two
/// full collections had turned aging on. Hono at 500 connections, fresh process each round
/// (bombardier, final VmHWM, gc-tuning build of v2-gc-aging-at-start 0d165975ae, x86_64
/// 4 vCPU, 2026-10-29, 3 rounds): 35.2-35.9 MB against 35.7-42.0, fastify 33.0-34.5 against
/// 33.1-34.6. Where the first aged survivors outlive their second minor, the measurement
/// costs that minor's second trace of them, once per process: EarleyBoyer at three fixed
/// lengths +0.1%, +1.1% (10M instructions: `mark_work` and object roots) and +0.4%, its long
/// run -0.01%.
const THROUGHPUT_AGES_FROM_START: bool = true;
/// Memory-first measures no aging: `MEMORY_FIRST_PROMOTION_AGE` always.
const NO_AGING: Ratio = Ratio::new(0, 1);

/// Fixed-point scale of the survival estimate.
pub(super) const SURVIVAL_SCALE: u32 = 1 << 10;

/// Which kind of collection the measured survival favors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Regime {
    /// Young allocations mostly die: minor collections reclaim them cheaply.
    Generational,
    /// Young allocations mostly survive: only full collections reclaim memory.
    FullOnly,
}

/// What pacing learned from the collections so far. Every transition is in
/// `GenerationalPacing::plan`.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PacingState {
    /// Smoothed share of young allocations that survived their first minor collection.
    survival: u32,
    /// Full collections left before a minor collection probes survival again.
    probe_in: u32,
    /// Doublings of the allocation cap after full collections that reclaimed little.
    pub(super) cap_backoff: u32,
    /// What the last full collection kept, which the next one compares its own with
    /// (`steady`); zero before the first.
    live_after_last_full: usize,
    /// Whether the last full collection kept no more than the one before it, within
    /// `steady_live_growth`: the live set has stopped growing, so what minor collections keep
    /// dies before a full one (`surviving_young_budget`).
    steady: bool,
    /// Weight minor collections promoted since the last full collection, which it compares
    /// with the old garbage it reclaims (`GenerationalPacing::promoted_garbage_aging`).
    promoted_since_full: usize,
    /// Whether the last full collection found most of what minors promoted since the one
    /// before dead (`GenerationalPacing::promoted_garbage_aging`): survivors that outlive a
    /// young generation and die soon after, which a wider one frees young
    /// (`GenerationalPacing::surviving_young_budget`).
    promotions_die_old: bool,
    /// Whether minors promote at `PromotionAge::OLDEST`, and what decides when that changes.
    aging: Aging,
    /// Where the old-generation sizing stands (`GenerationalPacing::old_sizing`).
    pub(super) old_generation: OldGenerationState,
    /// Smoothed resident bytes occupied per unit of allocation weight between full
    /// collections, times `RESIDENT_SCALE`; zero until two full collections measured it.
    resident_per_weight: usize,
    /// Resident bytes the last full collection kept.
    resident_after_full: usize,
}

/// The fixed-point scale of `PacingState::resident_per_weight`.
const RESIDENT_SCALE: usize = 256;
/// Eighths in a whole, for the resident headroom fraction.
const EIGHTHS_PER_WHOLE: usize = 8;

impl PacingState {
    pub(super) fn regime(&self, pacing: &GenerationalPacing) -> Regime {
        if self.survival > pacing.survival_limit {
            Regime::FullOnly
        } else {
            Regime::Generational
        }
    }
}

/// What a minor collection that kept survivors young found of the aged ones
/// (`PromotionAge::Second`): freed at their second minor collection, or promoted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct AgedFates {
    pub(crate) died: usize,
    pub(crate) promoted: usize,
}

impl AgedFates {
    pub(crate) fn add(&mut self, other: AgedFates) {
        self.died += other.died;
        self.promoted += other.promoted;
    }
}

/// The smoothed share, in `SURVIVAL_SCALE` parts, of aged survivors their second minor
/// collection frees, under which aging is turned off: tracing a survivor twice costs about
/// what promoting one that dies old does, so aging pays while at least half die young.
const AGED_DEATH_TO_KEEP_AGING: u32 = SURVIVAL_SCALE / 2;

/// Consecutive full collections that must find promotions dying old to turn aging on: one
/// such full is often a phase change (a start-up's garbage), whose aging is traced twice and
/// promoted anyway.
mod aging;
mod old_sizing;
use aging::Aging;
use old_sizing::{
    MEMORY_FIRST_OLD_SIZING, OldGenerationSizing, OldGenerationState, THROUGHPUT_OLD_SIZING,
};

const FULLS_FINDING_PROMOTED_GARBAGE_TO_AGE: u32 = 2;

/// What a finished collection measured.
#[derive(Clone, Copy, Debug)]
pub(super) struct CollectionOutcome {
    pub(super) full: bool,
    /// Live cells and records after this collection, which size the budgets.
    pub(super) live: usize,
    /// Live weight (cells, records and their payload) after this collection and the
    /// previous one, which measures survival in the unit allocation is charged in.
    pub(super) live_weight: usize,
    pub(super) previous_live_weight: usize,
    pub(super) live_after_full: usize,
    /// Live weight after the last full collection.
    pub(super) live_weight_after_full: usize,
    /// Weight allocated between the previous collection and this one.
    pub(super) allocated: usize,
    /// What this collection found of the survivors the previous one aged.
    pub(super) aged: AgedFates,
    /// Allocation weight since the last full collection.
    pub(super) since_full: usize,
    /// Record and payload bytes occupied when this full collection started and kept by it,
    /// and the weight charged since the previous full collection; zero for a minor.
    pub(super) resident_at_start: usize,
    pub(super) resident_live: usize,
    pub(super) since_previous_full: usize,
}

/// When the next collection runs (allocation weight from now) and whether it is full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct NextCollection {
    pub(super) threshold: usize,
    pub(super) full: bool,
}

/// Charges a collection's work to the work clock: the mutator's allocation since the last one,
/// and the live weight it traced (a minor collection traces only what the old generation did
/// not keep).
fn charge_collection_work(outcome: CollectionOutcome) {
    let traced = if outcome.full {
        outcome.live_weight
    } else {
        outcome
            .live_weight
            .saturating_sub(outcome.live_weight_after_full)
    };
    crate::clock::charge_work(
        (outcome
            .allocated
            .saturating_mul(old_sizing::WORK_MUTATOR_PER_ALLOCATED)
            + traced.saturating_mul(old_sizing::WORK_GC_PER_LIVE)) as u64,
    );
}

impl GenerationalPacing {
    /// The state transition after each collection, and the plan for the next one.
    pub(super) fn plan(
        &self,
        state: &mut PacingState,
        outcome: CollectionOutcome,
    ) -> NextCollection {
        state.aging.start(self.ages_from_start);
        charge_collection_work(outcome);
        self.old_sizing.after_collection(
            outcome.full,
            &mut state.old_generation,
            outcome.since_previous_full,
            outcome.live_weight,
        );
        if outcome.full {
            self.record_full_collection(state, outcome);
        }
        if !outcome.full && outcome.allocated > 0 {
            self.record_minor_collection(state, outcome);
        }
        let young = self.next_collection(state, &outcome);
        match state.regime(self) {
            Regime::Generational => young,
            Regime::FullOnly => self.full_only_plan(state, outcome, young),
        }
    }

    /// The young budget and the kind of the collection after `outcome`.
    fn next_collection(&self, state: &PacingState, outcome: &CollectionOutcome) -> NextCollection {
        NextCollection {
            // A heap whose promotions die old widens its young generation as a steady one
            // does: Boyer's rewrites promote 40% of each young generation, and its full
            // collections free most of it.
            threshold: self.surviving_young_budget(
                outcome.live,
                state.survival,
                state.steady || state.promotions_die_old,
            ),
            full: self.next_full(state, outcome),
        }
    }

    /// Whether the collection after `outcome` is full: old growth or allocation past the
    /// heap's sizing (`sized`), or live weight growth.
    fn next_full(&self, state: &PacingState, outcome: &CollectionOutcome) -> bool {
        self.sized(state).full_due(
            outcome.live_after_full,
            outcome.live,
            outcome.since_full,
            state.cap_backoff,
        ) || self.weight_growth_due(outcome.live_weight_after_full, outcome.live_weight)
    }

    /// This table with the old growth and allocation cap the heap's sizing has reached.
    pub(super) fn sized(self, state: &PacingState) -> Self {
        let growth = self.old_sizing.growth(&state.old_generation);
        Self {
            old_growth: growth,
            allocation_cap: growth,
            ..self
        }
    }

    pub(super) fn young_budget(&self, live: usize) -> usize {
        self.young
            .of(live)
            .min(self.maximum_young)
            .max(self.minimum_young)
    }

    pub(super) fn full_due(
        &self,
        live_after_full: usize,
        live: usize,
        since_full: usize,
        cap_backoff: u32,
    ) -> bool {
        self.old_growth_reached(live_after_full, live.saturating_sub(live_after_full))
            || self.allocation_cap_reached(live_after_full, since_full, cap_backoff)
    }

    /// Whether the property arena, holding `held` values against the `settled` values the last
    /// full collection left, has grown enough to make the next collection full. Only a full
    /// collection finds an old object dead and releases its run, while promotions extend the
    /// arena: TypeScript's compile kept each iteration's program until the next one replaced
    /// it, and the full that found it dead came 4-5M values later (10.4M against 4.2M live,
    /// about 20 MB of max RSS).
    pub(super) fn arena_growth_reached(&self, settled: usize, held: usize) -> bool {
        settled > 0
            && held.saturating_sub(settled)
                >= self.arena_growth.of(settled).max(self.minimum_arena_growth)
    }

    /// Whether `growth` past what the last full collection kept is enough old growth to make
    /// the next collection full.
    pub(super) fn old_growth_reached(&self, live_after_full: usize, growth: usize) -> bool {
        growth
            >= self
                .old_growth
                .of(live_after_full)
                .max(self.minimum_old_growth)
    }

    pub(super) fn weight_growth_due(&self, after_full: usize, live_weight: usize) -> bool {
        self.weight_growth.numerator > 0
            && live_weight.saturating_sub(after_full) >= self.weight_growth.of(after_full)
    }

    pub(super) fn allocation_cap_reached(
        &self,
        live_after_full: usize,
        since_full: usize,
        cap_backoff: u32,
    ) -> bool {
        let cap = self
            .allocation_cap
            .of(live_after_full)
            .max(self.minimum_allocation_cap);
        since_full >= cap.checked_shl(cap_backoff).unwrap_or(usize::MAX)
    }
}

pub use policy::{MemoryPolicy, memory_mix_has};
use tables::{MEMORY_FIRST_PACING, THROUGHPUT_PACING};

mod budget;
mod full;
mod policy;
mod tables;
#[cfg(test)]
mod tests;
