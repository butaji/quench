//! The sweep of a collection: the slots, then the records and strings beside them, and the side
//! records after those. It hands on the survivors each one lists (`Swept`), for the compaction
//! and pacing phases in `collect_finish`.

use super::collect_mark::Cycle;
use super::environment_scopes::release_scope;
use super::stopped_records::{StoppedRecordSweep, SweepFlags, SweepLists};
use super::*;

/// The strings sweep on a mark-pool worker once the heap holds this many cells: a quarter of the
/// count that makes a parallel mark worth its hand-off.
const PARALLEL_STRING_SWEEP_MINIMUM_CELLS: usize = PARALLEL_MARK_MINIMUM_CELLS / 4;

/// What a collection's sweep leaves for the phases after it.
pub(super) struct Swept {
    /// The live cells and records after the sweep.
    pub(super) live: usize,
    /// The payload of the survivors, summed by full sweeps only.
    pub(super) live_payload_bytes: usize,
    pub(super) compacts: bool,
    /// The owners of the property arena's slots, which a compaction lists.
    pub(super) property_owners: Vec<u64>,
    pub(super) lists: SweepLists,
    pub(super) payload_before_sweep: usize,
}

impl Heap {
    /// The sweep of a collection: the slots (`sweep_slots`), then the records and strings
    /// (`sweep_record_phase`), and the survivors each one lists.
    pub(super) fn sweep_marked(&mut self, cycle: &mut Cycle) -> Swept {
        let payload_before_sweep = self.payload_bytes;
        // Property-arena owners are listed during the sweep only for a full collection that
        // already knows it compacts: the lists hold an entry per live owner at the heap's peak.
        // A compaction that only this sweep's releases make due is decided after the sweep and
        // lists the survivors then (`list_property_owners`), so it runs in the same collection.
        let compacts = cycle.full && self.properties.compaction_due();
        let SweepOutput {
            mut live,
            mut live_payload_bytes,
            property_owners,
            ..
        } = self.sweep_slots(cycle, compacts);
        let mut lists = self.sweep_lists(compacts);
        let records_live =
            self.sweep_record_phase(cycle, compacts, &mut lists, &mut live_payload_bytes);
        live += records_live;
        Swept {
            live,
            live_payload_bytes,
            compacts,
            property_owners,
            lists,
            payload_before_sweep,
        }
    }

    /// The slot sweep: on the mark pool for a full collection with the room, serially otherwise.
    /// A freed slot may next hold another cell, so one bump of the view epoch covers the sweep.
    fn sweep_slots(&mut self, cycle: &mut Cycle, compacts: bool) -> SweepOutput {
        let sweep_pool = if cycle.full
            && !self.has_direct_records()
            && self.slots.len() >= PARALLEL_MARK_MINIMUM_CELLS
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
    /// phase's timers. Returns its live count.
    fn sweep_record_phase(
        &mut self,
        cycle: &mut Cycle,
        compacts: bool,
        lists: &mut SweepLists,
        live_payload_bytes: &mut usize,
    ) -> usize {
        let live = self.sweep_records(cycle.full, cycle.age, compacts, lists, live_payload_bytes);
        self.carry_owners(cycle);
        live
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
        let flags = self.sweep_flags(full, age, compacts);
        let string_worker = self.string_sweep_worker(full);
        let (mut string_out, records_live) =
            self.sweep_beside_strings(string_worker, flags, lists, live_payload_bytes);
        for text in std::mem::take(&mut string_out.dead_texts) {
            self.string_arenas.release(text);
        }
        self.string_arenas.prune_dead_leaves();
        self.payload_bytes = self.payload_bytes.saturating_sub(string_out.dead_bytes);
        *live_payload_bytes += string_out.live_bytes;
        let side_live = self.sweep_side_records(full, age);
        records_live + side_live + string_out.live
    }

    /// The flags a record sweep runs with. Taking the young function runs clears them.
    fn sweep_flags(&mut self, full: bool, age: PromotionAge, compacts: bool) -> SweepFlags {
        SweepFlags {
            full,
            age,
            compacts,
            young_function_runs: self.flags.take(HeapFlags::YOUNG_FUNCTION_RUNS),
            young_runs: self.properties.young_runs(),
        }
    }

    /// The mark-pool worker that sweeps the strings beside the records: a full collection with
    /// enough strings to pay for the hand-off, or any worker a forced parallel mark names.
    fn string_sweep_worker(&self, full: bool) -> Option<&'static ThreadPool> {
        (full
            && (self.parallel_mark_forced()
                || self.string_records.live_count() + self.small_strings.live_count()
                    >= PARALLEL_STRING_SWEEP_MINIMUM_CELLS))
            .then(parallel_mark::parallel_mark_pool)
            .flatten()
    }

    /// The strings and the record families, swept together: the strings on `string_worker` where
    /// there is one. Returns the strings' output, and the records' live count.
    fn sweep_beside_strings(
        &mut self,
        string_worker: Option<&ThreadPool>,
        flags: SweepFlags,
        lists: &mut SweepLists,
        live_payload_bytes: &mut usize,
    ) -> (StringSweepOutput, usize) {
        let mut string_out = StringSweepOutput::default();
        let (strings, mut records) = self.sweep_views(flags, lists, live_payload_bytes);
        let swept = sweep_on_worker(string_worker, strings, &mut string_out, &mut records);
        (string_out, swept)
    }

    /// The string sweep's and the record sweep's views of the heap, borrowed apart from one another.
    fn sweep_views<'a>(
        &'a mut self,
        flags: SweepFlags,
        lists: &'a mut SweepLists,
        live_payload_bytes: &'a mut usize,
    ) -> (StoppedStringSweep<'a>, StoppedRecordSweep<'a>) {
        let strings = StoppedStringSweep {
            records: &mut self.string_records,
            held: self.string_parts.get_mut(),
            small: &mut self.small_strings,
            atoms: &mut self.string_atoms,
            full: flags.full,
            age: flags.age,
        };
        let records = StoppedRecordSweep {
            flags,
            object_records: &mut self.object_records,
            function_records: &mut self.function_records,
            promise_records: &mut self.promise_records,
            await_records: &mut self.await_records,
            v128_records: &mut self.v128_records,
            iterator_records: &mut self.iterator_records,
            iterator_helpers: &mut self.iterator_helpers,
            generators: &mut self.generators,
            collection_records: &mut self.collection_records,
            collection_arenas: &mut self.collection_arenas,
            array_records: &mut self.array_records,
            properties: &mut self.properties,
            extras: &mut self.extras_arena,
            elements: &mut self.element_arena,
            payload_bytes: &mut self.payload_bytes,
            live_payload_bytes,
            abandoned_contexts: &mut self.abandoned_contexts,
            promise_rare: &mut self.promise_rare,
            lists,
        };
        (strings, records)
    }

    /// The environment, symbol and Wasm GC record sweeps, and the external bytes the dead symbols
    /// and Wasm GC objects release. Returns their live count.
    fn sweep_side_records(&mut self, full: bool, age: PromotionAge) -> usize {
        // A dead environment frees the owned scope it names and releases its slots' run
        // (`environment_arena`): the record's two arena-side owners.
        let scopes = &mut self.environment_scopes;
        let runs = &self.environment_runs;
        let (environment_live, _) = self.environment_records.sweep_disposing(
            full,
            age,
            false,
            |_, record| {
                release_scope(scopes, record.scope);
                runs.release(record.slots);
                true
            },
            |_| {},
        );
        // A dead symbol releases its description's run and the external bytes `alloc_symbol`
        // charged for it.
        let arenas = &self.string_arenas;
        let mut dead_description_bytes = 0;
        let (symbol_live, _) = self.symbol_records.sweep(full, age, false, |record| {
            if let RecordSweep::Dead(_record_id, symbol) = record {
                dead_description_bytes += symbol.description_units();
                arenas.release(symbol.description);
            }
        });
        self.external_bytes = self.external_bytes.saturating_sub(dead_description_bytes);
        // A Wasm GC object's payload is external bytes: charged as its record is allocated, and
        // uncharged when the record is swept.
        let mut dead_wasm_gc_bytes = 0;
        let (wasm_gc_live, _) = self.wasm_gc_records.sweep(full, age, false, |record| {
            if let RecordSweep::Dead(_record_id, record) = record {
                dead_wasm_gc_bytes += record.fields().allocated_bytes();
            }
        });
        self.external_bytes = self.external_bytes.saturating_sub(dead_wasm_gc_bytes);
        environment_live + symbol_live + wasm_gc_live
    }
}

/// Runs the string sweep on `string_worker` while `records` sweeps on this thread; without a
/// worker the strings sweep first. Returns the records' live count.
fn sweep_on_worker(
    string_worker: Option<&ThreadPool>,
    strings: StoppedStringSweep<'_>,
    string_out: &mut StringSweepOutput,
    records: &mut StoppedRecordSweep<'_>,
) -> usize {
    match string_worker {
        Some(pool) => pool.in_place_scope(|scope| {
            let out = &mut *string_out;
            scope.spawn(move |_| *out = strings.run());
            records.sweep_all()
        }),
        None => {
            *string_out = strings.run();
            records.sweep_all()
        }
    }
}
