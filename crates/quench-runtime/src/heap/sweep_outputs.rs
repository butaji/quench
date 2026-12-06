//! The sweep's borrowed state and results: slot slabs, parallel results, stopped strings.

use super::*;

pub(crate) struct Slot {
    pub(super) cell: Option<Cell>,
}

impl Slot {
    #[inline]
    pub(super) fn is_live(&self) -> bool {
        self.cell.is_some()
    }
}

pub(super) struct ParallelSweepSlab<'slots> {
    pub(super) base: usize,
    pub(super) slots: *mut Slot,
    pub(super) len: usize,
    pub(super) _borrow: std::marker::PhantomData<&'slots mut [Slot]>,
}

// SAFETY: these wrappers are built from the disjoint mutable slices returned
// by SlotArena::slabs_mut. Each wrapper is consumed by exactly one Rayon task,
// and all tasks join before any slot is read or mutated on the collector
// thread. The collection has stopped the mutator, and the task only reads live
// cells and takes dead cells from its unique slice.
unsafe impl Send for ParallelSweepSlab<'_> {}

impl<'slots> ParallelSweepSlab<'slots> {
    #[inline]
    pub(super) fn new(base: usize, slots: &'slots mut [Slot]) -> Self {
        Self {
            base,
            slots: slots.as_mut_ptr(),
            len: slots.len(),
            _borrow: std::marker::PhantomData,
        }
    }
}

#[derive(Default)]
pub(super) struct ParallelSweepResult {
    pub(super) slab: u32,
    pub(super) live: usize,
    pub(super) property_owners: Vec<u64>,
    pub(super) free_slots: FreeSlotBitmap,
    pub(super) released_properties: Vec<ValueVec>,
    pub(super) rc_cells: Vec<StoppedCellDrop>,
    pub(super) external_bytes: usize,
    pub(super) live_payload_bytes: usize,
    pub(super) abandoned_contexts: AbandonedHostContexts,
    pub(super) swept_slots: usize,
}

/// The string family's sweep in a full collection, run on a mark-pool worker while the
/// collector sweeps the other families (`collect_with_object_roots`). It touches only the
/// string records, the small strings and `StringAtoms`, which no other family's sweep reads. A dead string that
/// shares an `Rc` is handed back for the collector thread to drop after the join, as
/// `StoppedCellDrop` hands back cells: another family's dead record may drop a clone of the
/// same `Rc` at the same time.
pub(super) struct StoppedStringSweep<'a> {
    pub(super) records: &'a mut StringRecordSpace,
    pub(super) small: &'a mut small_strings::SmallStringSpace,
    pub(super) atoms: &'a mut string_atoms::StringAtoms,
    pub(super) full: bool,
    pub(super) age: PromotionAge,
}

#[derive(Default)]
pub(super) struct StringSweepOutput {
    pub(super) live: usize,
    pub(super) freed: usize,
    /// Units of the surviving strings, summed by full sweeps only.
    pub(super) live_bytes: usize,
    pub(super) dead_bytes: usize,
    /// Dead strings sharing an `Rc`, for the collector thread to drop.
    pub(super) rc_strings: Vec<JsString>,
    /// Dead small strings holding a written text, for the collector thread to drop.
    pub(super) rc_small: Vec<SmallParts>,
}

// SAFETY: the job holds exclusive borrows of the string records, small strings and atoms, which no other
// code reads until the scope joins, with the mutator stopped. On a worker it drops only
// strings whose drop writes no reference count (`JsString::drop_is_local`,
// `SmallParts::drop_is_local`) and reads the
// others' units without cloning them, so no count is written off the collector thread.
unsafe impl Send for StoppedStringSweep<'_> {}
// SAFETY: as above; `rc_strings` is only moved across the join, never touched on the worker
// after the push.
unsafe impl Send for StringSweepOutput {}

impl StoppedStringSweep<'_> {
    pub(super) fn run(self, on_worker: bool) -> StringSweepOutput {
        let mut out = StringSweepOutput::default();
        let atoms = self.atoms;
        self.records.warm_before_drop(JsString::prefetch_allocation);
        // Survivors are visited only by a full sweep, which recounts the payload ledger.
        let (live, freed) =
            self.records
                .sweep(self.full, self.age, self.full, |record| match record {
                    RecordSweep::Keep(_, string) => out.live_bytes += string.flat_unit_bytes(),
                    RecordSweep::Dead(record_id, string) => {
                        atoms.forget(record_id);
                        out.dead_bytes += string.flat_unit_bytes();
                        if on_worker && !string.drop_is_local() {
                            out.rc_strings.push(string);
                        }
                    }
                });
        // Small strings share no atom or record with them; their texts are payload as well.
        let (small_live, small_freed) =
            self.small
                .sweep(self.full, self.age, self.full, |record| match record {
                    RecordSweep::Keep(_, parts) => out.live_bytes += parts.text_bytes(),
                    RecordSweep::Dead(_, parts) => {
                        out.dead_bytes += parts.text_bytes();
                        if on_worker && !parts.drop_is_local() {
                            out.rc_small.push(parts);
                        }
                    }
                });
        (out.live, out.freed) = (live + small_live, freed + small_freed);
        out
    }
}

#[derive(Default)]
pub(super) struct SweepOutput {
    pub(super) live: usize,
    /// Payload of the surviving cells, summed by full sweeps only.
    pub(super) live_payload_bytes: usize,
    pub(super) property_owners: Vec<u64>,
    pub(super) freed_cells: usize,
    pub(super) swept_slots: usize,
}
