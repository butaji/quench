use super::*;
use super::extras_arena::ExtrasReader;

/// The accounts a serial sweep settles as it releases dead cells, borrowed apart from the
/// slots and marks it walks.
struct CellRelease<'heap> {
    properties: &'heap mut ValueArena,
    extras: &'heap mut ExtrasArena,
    elements: &'heap mut ElementArena,
    external_bytes: &'heap mut usize,
    payload_bytes: &'heap mut usize,
    abandoned_contexts: &'heap mut AbandonedHostContexts,
    promise_rare: &'heap mut PromiseRareTable,
}

/// The free-slot lists a serial sweep lists its released slots in.
struct FreeSlotLists<'heap> {
    free_by_slab: &'heap mut Vec<FreeSlotBitmap>,
    free_slabs: &'heap mut Vec<u32>,
    freed_cells: usize,
}

/// The heap accounts a parallel full sweep settles each swept slab into, borrowed apart from
/// the slots its tasks walk.
struct SweepSettlement<'heap> {
    properties: &'heap mut ValueArena,
    extras: &'heap mut ExtrasArena,
    elements: &'heap mut ElementArena,
    external_bytes: &'heap mut usize,
    abandoned_contexts: &'heap mut AbandonedHostContexts,
    free_by_slab: &'heap mut Vec<FreeSlotBitmap>,
    free_slabs: &'heap mut Vec<u32>,
    promise_rare: &'heap mut PromiseRareTable,
}

impl<'slots> ParallelSweepSlab<'slots> {
    pub(super) fn sweep(
        &mut self,
        marks: &[AtomicU64],
        extras: &ExtrasReader<'_>,
        promises: &PromiseRareTable,
        compacts: bool,
    ) -> ParallelSweepResult {
        let mut result = ParallelSweepResult {
            slab: (self.base / SLOTS_PER_SLAB) as u32,
            ..ParallelSweepResult::default()
        };
        // SAFETY: the wrapper exclusively owns this disjoint slab until the
        // joined Rayon task returns. No other code accesses its cells during
        // the stop-the-world sweep.
        let slots = unsafe { std::slice::from_raw_parts_mut(self.slots, self.len) };
        for (offset, slot) in slots.iter_mut().enumerate() {
            let Some(cell) = slot.cell.as_ref() else {
                continue;
            };
            let index = self.base + offset;
            if Heap::marked(marks, index) {
                result.record_live(cell, index, compacts, extras);
            } else {
                result.release_dead(slot, offset, extras, promises);
            }
        }
        result
    }
}

impl ParallelSweepResult {
    /// Counts a marked cell as live, and its object as an owner to compact when `compacts`
    /// and its property range compacts.
    fn record_live(&mut self, cell: &Cell, index: usize, compacts: bool, extras: &impl ExtrasRead) {
        self.live += 1;
        self.live_payload_bytes += cell.payload_bytes();
        if let Some(object) = cell.object()
            && compacts
            && object.properties(extras).has_compact_range()
        {
            self.property_owners.push(pack_offset_owner(
                object.properties(extras).start_offset(),
                index,
            ));
        }
    }

    /// Takes an unmarked cell out of its slot and counts what it held for the settlement; the
    /// slot is listed as free, and a cell that a reference count holds drops on its owner.
    fn release_dead(
        &mut self,
        slot: &mut Slot,
        offset: usize,
        extras: &impl ExtrasRead,
        promises: &PromiseRareTable,
    ) {
        let cell = slot.cell.take().expect("occupied dead sweep slot");
        self.external_bytes = self.external_bytes.saturating_add(cell.external_bytes());
        if let Cell::Promise(promise) = &cell {
            self.abandoned_contexts.abandon(&promise.record, promises);
            self.released_promise_rare.extend(promise.record.rare_id());
        }
        if let Some(object) = cell.object() {
            self.released_properties.push(object.properties(extras));
            if let Some(record) = object.extras_id() {
                self.released_extras.push(record);
            }
        }
        self.free_slots.insert(offset);
        let dead = StoppedCellDrop(Some(cell));
        if cell_rc_drop_lock(dead.0.as_ref().expect("dead sweep cell")).is_some() {
            self.rc_cells.push(dead);
        } else {
            drop(dead);
        }
    }
}

impl SweepSettlement<'_> {
    /// Settles one swept slab: its abandoned host contexts, its freed slots and bytes, its
    /// reference-counted dead cells, and its counts into `output`.
    fn settle(&mut self, result: ParallelSweepResult, output: &mut SweepOutput) {
        let ParallelSweepResult {
            slab,
            live,
            property_owners,
            free_slots,
            released_properties,
            released_extras,
            rc_cells,
            external_bytes,
            live_payload_bytes,
            abandoned_contexts,
            released_promise_rare,
        } = result;
        self.abandoned_contexts.append(abandoned_contexts);
        for id in released_promise_rare {
            self.promise_rare.remove(id.get());
        }
        let freed_cells = free_slots.len();
        if freed_cells > 0 {
            self.list_free_slab(slab, &free_slots, released_properties, external_bytes);
        }
        for record in released_extras {
            release_extras_record(record, self.extras, self.elements);
        }
        for cell in rc_cells {
            cell.drop_on_owner();
        }
        output.live += live;
        output.live_payload_bytes += live_payload_bytes;
        output.property_owners.extend(property_owners);
        output.freed_cells += freed_cells;
    }

    /// Lists a slab's released slots as free and settles the properties and external bytes its
    /// dead cells held.
    fn list_free_slab(
        &mut self,
        slab: u32,
        free_slots: &FreeSlotBitmap,
        released_properties: Vec<ValueVec>,
        external_bytes: usize,
    ) {
        let slab_free = &mut self.free_by_slab[slab as usize];
        if slab_free.is_empty() {
            self.free_slabs.push(slab);
        }
        slab_free.merge(free_slots);
        for properties in released_properties {
            self.properties.release(properties);
        }
        *self.external_bytes = self.external_bytes.saturating_sub(external_bytes);
    }
}

impl Heap {
    pub(super) fn sweep_full_parallel(&mut self, pool: &ThreadPool, compacts: bool) -> SweepOutput {
        self.collection_state = CollectionState::Sweeping;
        let mut slabs = self
            .slots
            .slabs_mut()
            .map(|(base, slots)| ParallelSweepSlab::new(base, slots))
            .collect::<Vec<_>>();
        let mut output = SweepOutput::default();
        for batch in slabs.chunks_mut(PARALLEL_SWEEP_SLAB_BATCH_SIZE) {
            // The workers read the extras and marks; the reader's borrow ends before the
            // settlement takes its own, so no worker writes an arena.
            let results = {
                let marks = &self.marks;
                let extras = self.extras_arena.reader();
                let promises = &self.promise_rare;
                pool.install(|| {
                    batch
                        .par_iter_mut()
                        .map(|slab| slab.sweep(marks, &extras, promises, compacts))
                        .collect::<Vec<_>>()
                })
            };
            let mut settlement = SweepSettlement {
                properties: &mut self.properties,
                extras: &mut self.extras_arena,
                elements: &mut self.element_arena,
                external_bytes: &mut self.external_bytes,
                abandoned_contexts: &mut self.abandoned_contexts,
                free_by_slab: &mut self.free_by_slab,
                free_slabs: &mut self.free_slabs,
                promise_rare: &mut self.promise_rare,
            };
            for result in results {
                settlement.settle(result, &mut output);
            }
        }
        output
    }
    /// Sweeps the slots: every slot for a `full` collection, else the young ones, aging and
    /// promoting their survivors under `age` and listing in `promoted_cells` the aged cells it
    /// promotes.
    pub(super) fn sweep_serial(
        &mut self,
        full: bool,
        compacts: bool,
        age: PromotionAge,
        promoted_cells: &mut Vec<Value>,
    ) -> SweepOutput {
        self.collection_state = CollectionState::Sweeping;
        let mut output = SweepOutput::default();
        output.property_owners.reserve_exact(if compacts {
            self.property_owner_counts.0
        } else {
            0
        });
        let mut sweep = SerialSweep::of(self);
        if full {
            sweep.sweep_all_slots(compacts, &mut output);
        } else {
            sweep.sweep_young_slots(age, promoted_cells, &mut output);
        }
        output.freed_cells = sweep.free.freed_cells;
        output
    }
}

/// The borrows of one serial sweep, taken apart from one another so the slots, marks and young
/// generation can be walked while dead cells are released and their slots listed as free.
struct SerialSweep<'heap> {
    slots: &'heap mut SlotArena,
    marks: &'heap [AtomicU64],
    young: &'heap mut YoungSlots,
    aged: &'heap mut Vec<u64>,
    remembered: &'heap mut Vec<u32>,
    remembered_marks: &'heap mut Vec<u64>,
    old_live: &'heap mut usize,
    aged_fates: &'heap mut pacing::AgedFates,
    release: CellRelease<'heap>,
    free: FreeSlotLists<'heap>,
}

impl<'heap> SerialSweep<'heap> {
    /// Borrows the heap's slots, marks, young generation and accounts apart from one another.
    fn of(heap: &'heap mut Heap) -> Self {
        Self {
            slots: &mut heap.slots,
            marks: heap.marks.as_slice(),
            young: &mut heap.young,
            aged: &mut heap.aged,
            remembered: &mut heap.remembered,
            remembered_marks: &mut heap.remembered_marks,
            old_live: &mut heap.old_live,
            aged_fates: &mut heap.aged_fates,
            release: CellRelease {
                properties: &mut heap.properties,
                extras: &mut heap.extras_arena,
                elements: &mut heap.element_arena,
                external_bytes: &mut heap.external_bytes,
                payload_bytes: &mut heap.payload_bytes,
                abandoned_contexts: &mut heap.abandoned_contexts,
                promise_rare: &mut heap.promise_rare,
            },
            free: FreeSlotLists {
                free_by_slab: &mut heap.free_by_slab,
                free_slabs: &mut heap.free_slabs,
                freed_cells: 0,
            },
        }
    }

    /// Sweeps every slot of a full collection: a marked cell is live, an unmarked one is released
    /// and its slot freed.
    fn sweep_all_slots(&mut self, compacts: bool, output: &mut SweepOutput) {
        for (base, slab) in self.slots.slabs_mut() {
            for (offset, slot) in slab.iter_mut().enumerate() {
                let index = base + offset;
                if Heap::marked(self.marks, index) {
                    let properties = &*self.release.properties;
                    let extras = &*self.release.extras;
                    tally_live_serial_slot(slot, index, compacts, properties, extras, output);
                } else if self.release.release_cell(slot) {
                    let word = index / u64::BITS as usize;
                    self.free
                        .free_word(word, 1_u64 << (index % u64::BITS as usize));
                }
            }
        }
    }

    /// Ages, promotes or frees the young slots, and settles the young generation's counts.
    fn sweep_young_slots(
        &mut self,
        age: PromotionAge,
        promoted_cells: &mut Vec<Value>,
        output: &mut SweepOutput,
    ) {
        // Each young cell is freed, promoted (left marked), or, when `age` ages it on
        // its first survival, aged: unmarked and young for one more minor collection.
        // An aged cell is freed or promoted whatever `age` is now.
        let slots = &mut *self.slots;
        let release = &mut self.release;
        let free = &mut self.free;
        let young = self.young.sweep(
            self.marks,
            self.aged,
            age,
            promoted_cells,
            |index| {
                slots
                    .get_mut(index)
                    .is_some_and(|slot| release.release_cell(slot))
            },
            |word, bits| free.free_word(word, bits),
        );
        clear_remembered(self.remembered, self.remembered_marks);
        *self.old_live = self.old_live.saturating_add(young.promoted);
        output.live = *self.old_live + young.stays_young;
        self.aged_fates.add(young.aged_fates);
    }
}

impl CellRelease<'_> {
    /// Releases `slot`'s cell, if it has one, and settles what it held; says whether it had one.
    fn release_cell(&mut self, slot: &mut Slot) -> bool {
        match &slot.cell {
            None => return false,
            Some(Cell::BigInt(_) | Cell::ExactInt64(_)) => {
                // BigInt owns spilled digits released by drop; ExactInt64 owns no external payload.
                if let Some(Cell::BigInt(value)) = &mut slot.cell {
                    // SAFETY: dropped once; the slot then holds no cell.
                    unsafe { std::ptr::drop_in_place(value) };
                }
                // SAFETY: `ExactInt64` and dropped `BigInt` own no remaining memory or properties.
                unsafe { std::ptr::write(&mut slot.cell, None) };
            }
            Some(_) => {
                let cell = slot.cell.take().unwrap();
                self.settle_freed_cell(&cell);
            }
        }
        true
    }

    /// Settles the accounts a freed cell held: its external and payload bytes, its abandoned
    /// host context and its properties.
    fn settle_freed_cell(&mut self, cell: &Cell) {
        *self.external_bytes = self.external_bytes.saturating_sub(cell.external_bytes());
        *self.payload_bytes = self.payload_bytes.saturating_sub(cell.payload_bytes());
        if let Cell::Promise(promise) = cell {
            promise.record.release(self.promise_rare, self.abandoned_contexts);
        }
        if let Some(object) = cell.object() {
            object.release_storage(self.properties, self.extras, self.elements);
        }
    }
}

impl FreeSlotLists<'_> {
    /// Lists the slots `bits` names in the heap's word `word` of slots as free.
    fn free_word(&mut self, word: usize, bits: u64) {
        let slab = word / FREE_SLOT_WORDS;
        let slab_free = &mut self.free_by_slab[slab];
        if slab_free.is_empty() {
            self.free_slabs.push(slab as u32);
        }
        slab_free.insert_word(word % FREE_SLOT_WORDS, bits);
        self.freed_cells += bits.count_ones() as usize;
    }
}

/// Counts a marked cell of a full sweep as live, and its object as an owner to compact when
/// `compacts` and its property range compacts.
fn tally_live_serial_slot(
    slot: &Slot,
    index: usize,
    compacts: bool,
    properties: &ValueArena,
    extras: &impl ExtrasRead,
    output: &mut SweepOutput,
) {
    output.live += 1;
    output.live_payload_bytes += slot.cell.as_ref().map_or(0, Cell::payload_bytes);
    if let Some(object) = slot.cell.as_ref().and_then(Cell::object)
        && compacts
        && properties.has_compact_range(object.properties(extras))
    {
        output.property_owners.push(pack_offset_owner(
            object.properties(extras).start_offset(),
            index,
        ));
    }
}

/// Clears the remembered marks of the old owners a minor collection has now swept past.
fn clear_remembered(remembered: &mut Vec<u32>, remembered_marks: &mut [u64]) {
    for index in remembered.iter().copied() {
        let index = index as usize;
        remembered_marks[index / u64::BITS as usize] &= !(1 << (index % u64::BITS as usize));
    }
    remembered.clear();
}
