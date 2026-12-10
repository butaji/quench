//! The sweep of a collection: the slots, then the records and strings beside them, and the side
//! records after those. It hands on the survivors each one lists (`Swept`), for the compaction
//! and pacing phases in `collect_finish`.

use super::collect_mark::Cycle;
use super::stopped_records::{StoppedRecordSweep, SweepFlags, SweepLists};
use super::*;

/// The `sweep_phase_nanos` slot of the slot sweep.
#[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
const SWEEP_PHASE_SLOTS: usize = 0;
/// The `sweep_phase_nanos` slot of the record sweeps.
#[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
const SWEEP_PHASE_RECORDS: usize = 1;
/// The strings sweep on a mark-pool worker once the heap holds this many cells: a quarter of the
/// count that makes a parallel mark worth its hand-off.
const PARALLEL_STRING_SWEEP_MINIMUM_CELLS: usize = PARALLEL_MARK_MINIMUM_CELLS / 4;

/// What a collection's sweep leaves for the phases after it.
pub(super) struct Swept {
    /// The live cells and records after the sweep.
    pub(super) live: usize,
    /// The live slots the slot sweep kept, before any record was swept (`old_live`).
    pub(super) legacy_live: usize,
    /// The payload of the survivors, summed by full sweeps only.
    pub(super) live_payload_bytes: usize,
    pub(super) compacts: bool,
    /// The owners of the property arena's slots, which a compaction lists.
    pub(super) property_owners: Vec<u64>,
    pub(super) lists: SweepLists,
    pub(super) payload_before_sweep: usize,
    pub(super) trace_sweep_started: Option<std::time::Instant>,
    pub(super) trace_records_us: u128,
    #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
    pub(super) sweep_started: std::time::Instant,
}

impl Heap {
    /// The sweep of a collection: the slots (`sweep_slots`), then the records and strings
    /// (`sweep_record_phase`), and the survivors each one lists.
    pub(super) fn sweep_marked(&mut self, cycle: &mut Cycle) -> Swept {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let sweep_started = std::time::Instant::now();
        let payload_before_sweep = self.payload_bytes;
        let trace_sweep_started = cycle.trace_started.map(|_| std::time::Instant::now());
        // Property-arena owners are listed during the sweep only for a full collection that
        // already knows it compacts: the lists hold an entry per live owner at the heap's peak.
        // A compaction that only this sweep's releases make due is decided after the sweep and
        // lists the survivors then (`list_property_owners`), so it runs in the same collection.
        let compacts = cycle.full && self.properties.compaction_due();
        let SweepOutput {
            mut live,
            mut live_payload_bytes,
            property_owners,
            freed_cells,
            swept_slots,
        } = self.sweep_slots(cycle, compacts);
        let legacy_live = live;
        let mut lists = self.sweep_lists(compacts);
        let (records_live, trace_records_us) =
            self.sweep_record_phase(cycle, compacts, &mut lists, &mut live_payload_bytes);
        live += records_live;
        self.count_swept_slots(swept_slots, freed_cells);
        Swept {
            live,
            legacy_live,
            live_payload_bytes,
            compacts,
            property_owners,
            lists,
            payload_before_sweep,
            trace_sweep_started,
            trace_records_us,
            #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
            sweep_started,
        }
    }

    /// The slot sweep: on the mark pool for a full collection with the room, serially otherwise.
    /// A freed slot may next hold another cell, so one bump of the view epoch covers the sweep.
    fn sweep_slots(&mut self, cycle: &mut Cycle, compacts: bool) -> SweepOutput {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let started = std::time::Instant::now();
        let sweep_pool = if cycle.full
            && !self.has_direct_records()
            && self.slots.len() >= PARALLEL_MARK_MINIMUM_CELLS
            && !cfg!(feature = "profile-memory")
        {
            parallel_mark::parallel_mark_pool()
        } else {
            None
        };
        let output = if let Some(pool) = sweep_pool {
            self.sweep_full_parallel(pool, compacts)
        } else {
            self.sweep_serial(
                cycle.full,
                compacts,
                cycle.age,
                &mut cycle.remembered_owners,
            )
        };
        if output.freed_cells > 0 {
            buffer_bytes::bump_view_epoch();
        }
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            self.gc_profile.sweep_phase_nanos[SWEEP_PHASE_SLOTS] +=
                started.elapsed().as_nanos() as u64;
        }
        output
    }

    /// The lists the record sweeps fill for the phases after them. The direct property owners
    /// are reserved at the count the last compaction listed.
    fn sweep_lists(&self, compacts: bool) -> SweepLists {
        SweepLists {
            direct_property_owners: Vec::with_capacity(if compacts {
                self.property_owner_counts.1
            } else {
                0
            }),
            young_owners: Vec::new(),
            young_arrays: Vec::new(),
            narrowable_arrays: Vec::new(),
        }
    }

    /// The records phase: the records and strings, the owners the collection carries, and the
    /// phase's timers. Returns its live count and its traced time in microseconds.
    fn sweep_record_phase(
        &mut self,
        cycle: &mut Cycle,
        compacts: bool,
        lists: &mut SweepLists,
        live_payload_bytes: &mut usize,
    ) -> (usize, u128) {
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        let records_started = std::time::Instant::now();
        let trace_records_started = cycle.trace_started.map(|_| std::time::Instant::now());
        let live = self.sweep_records(cycle.full, cycle.age, compacts, lists, live_payload_bytes);
        self.carry_owners(cycle);
        #[cfg(any(feature = "profile-aggregate", feature = "profile-gc-time"))]
        {
            self.gc_profile.sweep_phase_nanos[SWEEP_PHASE_RECORDS] +=
                records_started.elapsed().as_nanos() as u64;
        }
        let trace_records_us =
            trace_records_started.map_or(0, |started| started.elapsed().as_micros());
        (live, trace_records_us)
    }

    /// The owners a collection carries to the next one: the promoted records of every family,
    /// with the remembered owners it already has.
    fn carry_owners(&mut self, cycle: &mut Cycle) {
        if cycle.carries_owners {
            for (family, handle) in self.record_families_mut() {
                cycle
                    .remembered_owners
                    .extend(family.take_promoted().into_iter().map(handle));
            }
            self.carried_owners = std::mem::take(&mut cycle.remembered_owners);
        }
    }

    /// The slot counts of a sweep for the profile: the slots it swept and the cells it freed.
    #[cfg(feature = "profile-aggregate")]
    fn count_swept_slots(&mut self, swept_slots: usize, freed_cells: usize) {
        self.gc_profile.sweep_slots += swept_slots as u64;
        self.gc_profile.freed += freed_cells as u64;
    }

    /// The slot counts of a sweep for the profile: none without the aggregate profile.
    #[cfg(not(feature = "profile-aggregate"))]
    fn count_swept_slots(&mut self, _swept_slots: usize, _freed_cells: usize) {}

    /// The records and strings a collection sweeps, then the side records (`sweep_side_records`).
    /// Returns the live count of all of them.
    fn sweep_records(
        &mut self,
        full: bool,
        age: PromotionAge,
        compacts: bool,
        lists: &mut SweepLists,
        live_payload_bytes: &mut usize,
    ) -> usize {
        self.count_record_slots();
        let flags = self.sweep_flags(full, age, compacts);
        let string_worker = self.string_sweep_worker(full);
        let (mut string_out, (records_live, records_freed)) =
            self.sweep_beside_strings(string_worker, flags, lists, live_payload_bytes);
        // The strings that share an `Rc` die on the collector thread.
        drop(std::mem::take(&mut string_out.rc_strings));
        drop(std::mem::take(&mut string_out.rc_small));
        self.payload_bytes = self.payload_bytes.saturating_sub(string_out.dead_bytes);
        *live_payload_bytes += string_out.live_bytes;
        let (side_live, side_freed) = self.sweep_side_records(full, age);
        self.count_freed_records(records_freed + side_freed + string_out.freed);
        records_live + side_live + string_out.live
    }

    /// The flags a record sweep runs with. Taking the young function runs clears them.
    fn sweep_flags(&mut self, full: bool, age: PromotionAge, compacts: bool) -> SweepFlags {
        SweepFlags {
            full,
            age,
            compacts,
            narrow_arrays: self.narrow_runs,
            young_function_runs: std::mem::take(&mut self.young_function_runs),
            young_runs: self.properties.young_runs(),
        }
    }

    /// The record families' slots, counted for the profile.
    #[cfg(feature = "profile-aggregate")]
    fn count_record_slots(&mut self) {
        self.gc_profile.sweep_slots += self
            .record_families()
            .iter()
            .map(|(family, _)| family.high_water())
            .sum::<usize>() as u64;
    }

    /// The record families' slots, counted for the profile: none without the aggregate profile.
    #[cfg(not(feature = "profile-aggregate"))]
    fn count_record_slots(&mut self) {}

    /// The cells the record and side sweeps freed, counted for the profile.
    #[cfg(feature = "profile-aggregate")]
    fn count_freed_records(&mut self, freed: usize) {
        self.gc_profile.freed += freed as u64;
    }

    /// The cells the record and side sweeps freed, counted for the profile: none without the
    /// aggregate profile.
    #[cfg(not(feature = "profile-aggregate"))]
    fn count_freed_records(&mut self, _freed: usize) {}

    /// The mark-pool worker that sweeps the strings beside the records: a full collection with
    /// enough strings to pay for the hand-off, or any worker a forced parallel mark names.
    fn string_sweep_worker(&self, full: bool) -> Option<&'static ThreadPool> {
        (full
            && !cfg!(feature = "profile-memory")
            && (self.parallel_mark_forced()
                || self.string_records.live_count() + self.small_strings.live_count()
                    >= PARALLEL_STRING_SWEEP_MINIMUM_CELLS))
            .then(parallel_mark::parallel_mark_pool)
            .flatten()
    }

    /// The strings and the record families, swept together: the strings on `string_worker` where
    /// there is one. Returns the strings' output, and the records' live and freed counts.
    fn sweep_beside_strings(
        &mut self,
        string_worker: Option<&ThreadPool>,
        flags: SweepFlags,
        lists: &mut SweepLists,
        live_payload_bytes: &mut usize,
    ) -> (StringSweepOutput, (usize, usize)) {
        let strings = StoppedStringSweep {
            records: &mut self.string_records,
            small: &mut self.small_strings,
            atoms: &mut self.string_atoms,
            full: flags.full,
            age: flags.age,
        };
        let mut string_out = StringSweepOutput::default();
        let mut records = StoppedRecordSweep {
            flags,
            object_records: &mut self.object_records,
            function_records: &mut self.function_records,
            promise_records: &mut self.promise_records,
            await_records: &mut self.await_records,
            v128_records: &mut self.v128_records,
            iterator_records: &mut self.iterator_records,
            collection_records: &mut self.collection_records,
            array_records: &mut self.array_records,
            properties: &mut self.properties,
            payload_bytes: &mut self.payload_bytes,
            live_payload_bytes: &mut *live_payload_bytes,
            abandoned_contexts: &mut self.abandoned_contexts,
            sparse_arrays: &mut self.sparse_arrays,
            #[cfg(feature = "profile-memory")]
            memory_profile: &mut self.memory_profile,
            lists,
        };
        let swept = sweep_on_worker(string_worker, strings, &mut string_out, &mut records);
        (string_out, swept)
    }

    /// The environment, symbol and Wasm GC record sweeps, and the external bytes the dead symbols
    /// and Wasm GC objects release. Returns their live and freed counts.
    fn sweep_side_records(&mut self, full: bool, age: PromotionAge) -> (usize, usize) {
        // An environment owns no arena storage; dropping a dead one frees its slots.
        let (environment_live, environment_freed) =
            self.environment_records.sweep(full, age, false, |_| {});
        // A symbol owns no arena storage; a dead one releases its description, which
        // `alloc_symbol` charged as external bytes.
        let mut dead_description_bytes = 0;
        let (symbol_live, symbol_freed) = self.symbol_records.sweep(full, age, false, |record| {
            if let RecordSweep::Dead(_record_id, symbol) = record {
                dead_description_bytes += symbol
                    .description
                    .as_ref()
                    .map_or(0, |description| description.len());
                #[cfg(feature = "profile-memory")]
                self.memory_profile
                    .freed_symbol(Value::direct_symbol(_record_id));
            }
        });
        self.external_bytes = self.external_bytes.saturating_sub(dead_description_bytes);
        // A Wasm GC object's payload is external bytes: charged as its record is allocated, and
        // uncharged when the record is swept.
        let mut dead_wasm_gc_bytes = 0;
        let (wasm_gc_live, wasm_gc_freed) =
            self.wasm_gc_records.sweep(full, age, false, |record| {
                if let RecordSweep::Dead(_record_id, record) = record {
                    dead_wasm_gc_bytes += record.allocated_bytes();
                }
            });
        self.external_bytes = self.external_bytes.saturating_sub(dead_wasm_gc_bytes);
        (
            environment_live + symbol_live + wasm_gc_live,
            environment_freed + symbol_freed + wasm_gc_freed,
        )
    }
}

/// Runs the string sweep on `string_worker` while `records` sweeps on this thread; without a
/// worker the strings sweep first. Returns the records' live and freed counts.
fn sweep_on_worker(
    string_worker: Option<&ThreadPool>,
    strings: StoppedStringSweep<'_>,
    string_out: &mut StringSweepOutput,
    records: &mut StoppedRecordSweep<'_>,
) -> (usize, usize) {
    match string_worker {
        Some(pool) => pool.in_place_scope(|scope| {
            let out = &mut *string_out;
            scope.spawn(move |_| *out = strings.run(true));
            records.sweep_all()
        }),
        None => {
            *string_out = strings.run(false);
            records.sweep_all()
        }
    }
}
