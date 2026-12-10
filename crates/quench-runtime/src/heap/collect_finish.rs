//! The end of a collection after its sweep: the arrays the sweep listed, the property arena's
//! compaction or evacuation, the pacing that plans the next collection, and the close of this one
//! (`Heap::collect_with_object_roots`).

use super::collect_mark::Cycle;
use super::collect_sweep::Swept;
use super::*;

/// The arena grows by one of this many parts (an eighth) since the last narrow pass before the
/// next one runs (`narrow_pass`).
const NARROW_PASS_GROWTH_SHARE: usize = 8;
/// Full collections after which a narrow pass runs whatever the growth (`narrow_pass`).
const NARROW_PASS_FULL_INTERVAL: u32 = 8;
/// The `sweep_phase_nanos` slot of the compaction phase, after the slot and record phases.
const SWEEP_PHASE_COMPACTION: usize = 2;

/// The mark and sweep times of a traced collection, in microseconds: the mark, then the sweep.
fn collection_trace_times(cycle: &Cycle, swept: &Swept) -> (u128, u128) {
    cycle
        .trace_started
        .zip(swept.trace_sweep_started)
        .map_or((0, 0), |(started, sweep)| {
            ((sweep - started).as_micros(), sweep.elapsed().as_micros())
        })
}

impl Heap {
    /// The phases after a collection's sweep, in order.
    pub(super) fn finish_sweep(
        &mut self,
        cycle: &Cycle,
        mut swept: Swept,
        has_closure_reads: bool,
    ) {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let compaction_started = std::time::Instant::now();
        self.settle_swept_arrays(cycle.full, &mut swept);
        self.settle_property_storage(cycle.full, &mut swept);
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            self.gc_profile.sweep_phase_nanos[SWEEP_PHASE_COMPACTION] +=
                compaction_started.elapsed().as_nanos() as u64;
            self.gc_profile.sweep_nanos += swept.sweep_started.elapsed().as_nanos() as u64;
        }
        self.pace_collection(cycle, &swept, has_closure_reads);
        self.close_collection(cycle, &swept);
    }

    /// The arrays a sweep listed: a full sweep recounts the payload ledger from the survivors,
    /// the young element runs leave or survive the nursery, and the narrowable arrays narrow.
    fn settle_swept_arrays(&mut self, full: bool, swept: &mut Swept) {
        if full {
            // A full sweep recounts the ledger from the survivors: shrinking a live array
            // (truncation, `pop`, `splice`) is not charged back between full collections.
            self.payload_bytes = swept.live_payload_bytes;
        }
        for record_id in std::mem::take(&mut swept.lists.young_arrays) {
            // SAFETY: the sweep listed these from the records it kept.
            let array = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
            // Native tiers read backings in place as wide values: only an interpreted run
            // keeps narrow ones (`narrow_runs`).
            if self.narrow_runs {
                array.survive_nursery();
            } else {
                array.leave_nursery();
            }
        }
        self.narrow_swept_arrays(full, std::mem::take(&mut swept.lists.narrowable_arrays));
    }

    /// Narrows the arrays a sweep listed as narrowable, and traces what that saved.
    fn narrow_swept_arrays(&mut self, full: bool, narrowable_arrays: Vec<RecordId>) {
        let (candidates, mut narrowed, mut saved_total) = (narrowable_arrays.len(), 0usize, 0usize);
        for record_id in narrowable_arrays {
            // SAFETY: the sweep listed these from the records it kept.
            let saved =
                unsafe { self.array_records.get_live_mut_unbarriered(record_id) }.narrow_elements();
            narrowed += usize::from(saved != 0);
            saved_total += saved;
            self.payload_bytes = self.payload_bytes.saturating_sub(saved);
        }
        if full && crate::trace::Channel::Gc.on() {
            eprintln!(
                "[narrow-elements] candidates={candidates} narrowed={narrowed} saved={}KB",
                saved_total / 1024
            );
        }
    }

    /// The property arena after the sweep. A compaction moves every run, whether it was due
    /// before the sweep or the sweep made it due; otherwise the young survivors are evacuated and
    /// the narrow pass may run. A full collection settles the arena after either.
    fn settle_property_storage(&mut self, full: bool, swept: &mut Swept) {
        // A full collection whose sweep made a compaction due compacts now: the sweep listed no
        // owners, so they are listed from the survivors.
        let late_compaction = !swept.compacts && full && self.properties.compaction_due();
        let (property_owners, direct_property_owners) = if late_compaction {
            self.list_property_owners()
        } else {
            (
                std::mem::take(&mut swept.property_owners),
                std::mem::take(&mut swept.lists.direct_property_owners),
            )
        };
        if swept.compacts || late_compaction {
            // Compaction moves the young survivors with every other run and forgets the
            // nursery (`ValueArena::finish_compaction`): due after the sweep, it stays due,
            // as nothing after the sweep takes arena values back.
            debug_assert!(self.properties.compaction_due());
            self.property_owner_counts = (property_owners.len(), direct_property_owners.len());
            self.compact_property_arena(property_owners, direct_property_owners);
        } else {
            self.evacuate_young_runs(std::mem::take(&mut swept.lists.young_owners));
            self.narrow_property_runs(full);
        }
        if full {
            self.properties.settle_after_full();
        }
    }

    /// The narrow pass over the live runs of a full collection that does not compact. The pass
    /// visits every object record: it pays where property storage is large (8 MB and up), and is
    /// a cost of its own for a small arena of many objects.
    fn narrow_property_runs(&mut self, full: bool) {
        if full
            && self.narrow_runs
            && self.properties.resident_words() >= Self::NARROW_PASS_MIN_ARENA_WORDS
        {
            let resident = self.properties.resident_words();
            let (last, fulls) = self.narrow_pass;
            if resident > last + last / NARROW_PASS_GROWTH_SHARE
                || fulls >= NARROW_PASS_FULL_INTERVAL
            {
                self.narrow_live_runs();
                self.narrow_pass = (resident, 0);
            } else {
                self.narrow_pass = (last.min(resident), fulls + 1);
            }
        }
    }

    /// The pacing of a collection: the live weight it leaves, the budgets of the young generation
    /// and of external bytes, the plan of the next collection, and its traces.
    fn pace_collection(&mut self, cycle: &Cycle, swept: &Swept, has_closure_reads: bool) {
        let trace_times = collection_trace_times(cycle, swept);
        let live = swept.live;
        // Live weight in the units allocation is charged in: one per cell or record plus its
        // payload.
        let live_weight = live + self.payload_bytes / payload_unit();
        let allocated = self.allocated_since_collection();
        self.allocated_at_collection = self.allocated;
        self.external_since_collection = 0;
        self.external_collection_budget = self
            .external_bytes
            .max(self.pacing().minimum_external_budget);
        if cycle.full {
            self.settle_full_collection(swept, live, live_weight);
        }
        if cycle.trims_environments && has_closure_reads {
            self.live_at_environment_trim = Some(live);
        }
        let next = self.plan_next_collection(cycle, live, live_weight, allocated);
        if crate::trace::Channel::Gc.on() {
            self.trace_collection(cycle, swept, live_weight, allocated, trace_times, &next);
        }
        if cycle.full && crate::trace::Channel::StorageCensus.on() {
            self.trace_storage_census();
        }
        self.live_weight_after_previous = live_weight;
        self.set_young_budget(next.threshold);
        self.full_due = next.full;
        #[cfg(feature = "profile-aggregate")]
        self.record_survivor_profile(live, cycle.allocations_between_collections);
    }

    /// What a full collection starts over: its weights and resident figures, the nursery, the
    /// remembered set and the marks of the remembered owners.
    fn settle_full_collection(&mut self, swept: &Swept, live: usize, live_weight: usize) {
        self.weight_between_fulls = self.allocated_since_full();
        self.allocated_at_full = self.allocated;
        self.reclaimable_program_bytes_since_full = 0;
        self.old_live = swept.legacy_live;
        self.young.clear();
        self.remembered.clear();
        self.remembered_marks.fill(0);
        self.live_after_full = live;
        self.live_weight_after_full = live_weight;
        self.resident_after_full = self.occupied_resident_bytes();
    }

    /// The resident and weight figures of the plan's full collection: zero for a minor one.
    fn full_collection_figures(&self, full: bool) -> (usize, usize, usize) {
        if full {
            (
                self.resident_at_full_start,
                self.resident_after_full,
                self.weight_between_fulls,
            )
        } else {
            (0, 0, 0)
        }
    }

    /// The plan of the next collection: the pacing's, or the reference-counting plan while that
    /// is active.
    fn plan_next_collection(
        &mut self,
        cycle: &Cycle,
        live: usize,
        live_weight: usize,
        allocated: usize,
    ) -> pacing::NextCollection {
        let since_full = self.allocated_since_full();
        let mut aged = std::mem::take(&mut self.aged_fates);
        for (family, _) in self.record_families_mut() {
            aged.add(family.take_aged_fates());
        }
        let (resident_at_start, resident_live, since_previous_full) =
            self.full_collection_figures(cycle.full);
        let next = self.pacing().plan(
            &mut self.pacing_state,
            pacing::CollectionOutcome {
                full: cycle.full,
                live,
                live_weight,
                previous_live_weight: self.live_weight_after_previous,
                live_after_full: self.live_after_full,
                live_weight_after_full: self.live_weight_after_full,
                allocated,
                since_full,
                aged,
                resident_at_start,
                resident_live,
                since_previous_full,
            },
        );
        if self.rc_active {
            self.rc_plan(live)
        } else {
            next
        }
    }

    /// The `QUENCH_TRACE=gc` line of a collection: its mark, sweep and record times, its resident
    /// set, and the pacing it leaves.
    fn trace_collection(
        &self,
        cycle: &Cycle,
        swept: &Swept,
        live_weight: usize,
        allocated: usize,
        (mark_us, sweep_us): (u128, u128),
        next: &pacing::NextCollection,
    ) {
        let (full, live) = (cycle.full, swept.live);
        let trace_records_us = swept.trace_records_us;
        // Resident set size at this collection's end, so a pacing change can be judged
        // by its peak from one traced run.
        let rss_kb = resident_set_kb();
        eprintln!(
            "gc rss_kb={rss_kb} live_weight={live_weight} full={full} mark_us={mark_us} rc={:?} sweep_us={sweep_us} records_us={trace_records_us} resident_start={} resident_kept={} weight_between_fulls={} live={live} prev={} after_full={} alloc={} since_full={} next={next:?} state={:?} {}",
            self.rc_trace,
            self.resident_at_full_start,
            self.resident_after_full,
            self.weight_between_fulls,
            self.live_weight_after_previous,
            self.live_after_full,
            allocated,
            self.allocated_since_full(),
            self.pacing_state,
            self.properties.trace_summary()
        );
    }

    /// The allocation and survivor extremes of the collections so far (`GcProfile`).
    #[cfg(feature = "profile-aggregate")]
    fn record_survivor_profile(&mut self, live: usize, allocations_between_collections: u64) {
        self.gc_profile
            .aggregate
            .allocations_between_collections_total += allocations_between_collections;
        self.gc_profile.aggregate.survivors_total += live as u64;
        if self.collections == 1 {
            self.gc_profile
                .aggregate
                .allocations_between_collections_min = allocations_between_collections;
            self.gc_profile
                .aggregate
                .allocations_between_collections_max = allocations_between_collections;
            self.gc_profile.aggregate.survivors_min = live as u64;
            self.gc_profile.aggregate.survivors_max = live as u64;
        } else {
            let aggregate = &mut self.gc_profile.aggregate;
            aggregate.allocations_between_collections_min = aggregate
                .allocations_between_collections_min
                .min(allocations_between_collections);
            aggregate.allocations_between_collections_max = aggregate
                .allocations_between_collections_max
                .max(allocations_between_collections);
            self.gc_profile.aggregate.survivors_min =
                self.gc_profile.aggregate.survivors_min.min(live as u64);
            self.gc_profile.aggregate.survivors_max =
                self.gc_profile.aggregate.survivors_max.max(live as u64);
        }
    }

    /// The end of a collection: its survivors' peak, its dead prototypes, the memory it frees, and
    /// its state.
    fn close_collection(&mut self, cycle: &Cycle, swept: &Swept) {
        self.peak_survivors = self.peak_survivors.max(swept.live);
        self.retire_dead_prototypes();
        if cycle.full {
            self.return_freed_memory(swept.payload_before_sweep);
        }
        self.collection_state = CollectionState::Idle;
        #[cfg(feature = "profile-memory")]
        self.memory_profile.collection_finished();
    }
}
