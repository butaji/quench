//! The sweep's borrowed state and results: slot slabs, parallel results, stopped strings.

use super::*;
use crate::vm::wtf16::Parts;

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
    /// The extras records of the dead objects, released in settlement (the arena is shared by
    /// the workers while they sweep).
    pub(super) released_extras:
        Vec<crate::heap::side_arena::ArenaId<crate::heap::extras_arena::ExtrasRecord>>,
    pub(super) rc_cells: Vec<StoppedCellDrop>,
    pub(super) external_bytes: usize,
    pub(super) live_payload_bytes: usize,
    pub(super) abandoned_contexts: AbandonedHostContexts,
    /// The promise rare parts of the dead promises, freed in settlement (`SweepSettlement`).
    pub(super) released_promise_rare: Vec<std::num::NonZeroU32>,
}

/// The string family's sweep in a full collection, run on a mark-pool worker while the
/// collector sweeps the other families (`collect_with_object_roots`). It touches only the
/// string records, the small strings and `StringAtoms`, which no other family's sweep reads. A dead
/// string's run, flat or small, is not freed here: the worker lists it, and the collector returns it
/// to its arena (`StringArenas::release`) once the sweep joins, so no worker writes an arena.
pub(super) struct StoppedStringSweep<'a> {
    pub(super) records: &'a mut StringRecordSpace,
    pub(super) parts: &'a mut Slab<Parts>,
    pub(super) small: &'a mut small_strings::SmallStringSpace,
    pub(super) atoms: &'a mut string_atoms::StringAtoms,
    pub(super) full: bool,
    pub(super) age: PromotionAge,
}

#[derive(Default)]
pub(super) struct StringSweepOutput {
    pub(super) live: usize,
    /// Units of the surviving strings, summed by full sweeps only.
    pub(super) live_bytes: usize,
    pub(super) dead_bytes: usize,
    /// Dead texts, flat and small, whose runs the collector releases to their arenas after the join.
    pub(super) dead_texts: Vec<crate::staged::string_layout::StringText>,
}

// SAFETY: the job holds exclusive borrows of the string records, small strings and atoms, which
// no other code reads until the scope joins, with the mutator stopped. It writes no arena: the
// runs it kills are listed in `dead_texts` and released by the collector after the join.
unsafe impl Send for StoppedStringSweep<'_> {}

impl StoppedStringSweep<'_> {
    pub(super) fn run(self) -> StringSweepOutput {
        let mut out = StringSweepOutput::default();
        let atoms = self.atoms;
        let parts = self.parts;
        // Survivors are visited only by a full sweep, which recounts the payload ledger.
        let (live, _) = self
            .records
            .sweep(self.full, self.age, self.full, |record| match record {
                RecordSweep::Keep(_, record) => out.live_bytes += record.payload_bytes(),
                RecordSweep::Dead(record_id, record) => {
                    atoms.forget(record_id);
                    out.dead_bytes += record.payload_bytes();
                    out.dead_texts.push(record.text());
                    if let Some(slot) = record.parts_slot() {
                        parts.remove(slot);
                    }
                }
            });
        // Small strings share no atom or record with them; their texts are payload as well.
        let (small_live, _) =
            self.small
                .sweep(self.full, self.age, self.full, |record| match record {
                    RecordSweep::Keep(_, parts) => out.live_bytes += parts.text_bytes(),
                    RecordSweep::Dead(_, parts) => {
                        out.dead_bytes += parts.text_bytes();
                        out.dead_texts.extend(parts.text());
                    }
                });
        out.live = live + small_live;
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
}
