
use super::*;
use quench_edge::ShapeId;

impl Heap {
    /// Each program a live cell or function can still run or resolve names in
    /// (`Cell::program_references`).
    pub(crate) fn for_each_program_reference(
        &mut self,
        mut visit: impl FnMut(crate::vm::ProgramId),
    ) {
        self.function_records
            .for_each_live(|_, function| function.program().into_iter().for_each(&mut visit));
        self.await_records
            .for_each_live(|_, state| state.program_references(&mut visit));
        self.iterator_records.for_each_live(|_, iterator| {
            iterator.program_references(&self.generators, &mut visit)
        });
        self.environment_records.for_each_live(|_, environment| {
            if let Some(program) = self.scope_view(environment.scope).program() {
                visit(crate::vm::ProgramId::from_raw(program));
            }
        });
        self.for_each_cell(|cell| cell.program_references(&mut visit));
    }
    /// Registers a whole shape table, each shape's length and parent (a parent precedes its
    /// children), and, where representations are kept, their slot owners and their
    /// representations joined anew from the values live objects hold.
    pub(super) fn register_shape_layouts(&mut self, layouts: &[(usize, Option<(ShapeId, usize)>)]) {
        let tracking = self.properties.tracks();
        self.properties.reset_shapes();
        if tracking {
            self.properties.track();
        }
        for (shape, (length, parent)) in layouts.iter().copied().enumerate() {
            let shape = ShapeId::from_raw(shape as u32);
            debug_assert!(
                parent.is_none_or(|(parent, _)| parent.index() < shape.index()),
                "a parent precedes its children"
            );
            // The layouts are in table order, so each position is its shape's id.
            self.properties
                .register_derived_shape(shape, length, parent);
        }
        self.join_live_slot_values();
    }
    /// Moves the surviving young runs of `owners`, live direct objects and functions
    /// (`YoungOwner`), out of the nursery's young range, in the order of their starts, and
    /// ends the young cycle (`ValueArena::finish_young_cycle`).
    pub(super) fn evacuate_young_runs(&mut self, mut owners: Vec<(usize, YoungOwner)>) {
        owners.sort_unstable_by_key(|&(start, _)| start);
        for (_, owner) in owners {
            // SAFETY: the owners were listed from records the sweep kept.
            let object = match owner {
                YoungOwner::Object(record_id) => unsafe {
                    self.object_records.get_live_mut_unbarriered(record_id)
                },
                YoungOwner::Function(record_id) => {
                    &mut unsafe { self.function_records.get_live_mut_unbarriered(record_id) }.object
                }
            };
            let mut vector = object.properties(&self.extras_arena);
            // A promoted plain object's values may take a narrow run, as at compaction.
            let narrows = !object.has_extras();
            self.properties.evacuate_young(&mut vector, narrows);
            object.set_properties(
                vector,
                &mut self.properties,
                &mut self.extras_arena,
                &mut self.element_arena,
            );
        }
        self.properties.finish_young_cycle();
    }
    /// Moves each live plain object's ordinary run whose values all have a narrow form into a
    /// released range of the narrow class (`ValueArena::narrow_into_released`), at a full
    /// collection that does not compact: objects that grew after promotion.
    pub(super) fn narrow_live_runs(&mut self) {
        let Self {
            object_records,
            properties,
            extras_arena: extras,
            element_arena: elements,
            ..
        } = self;
        object_records.for_each_live_mut(|_, object| {
            if object.has_extras() {
                return;
            }
            let vector = object.properties(extras);
            if vector.is_narrow()
                || vector.is_dictionary()
                || vector.has_inline_property_storage()
                || properties.holds_young_run(vector)
            {
                return;
            }
            if let Some(narrow) = properties.narrow_into_released(vector) {
                object.set_properties(narrow, properties, extras, elements);
            }
        });
    }
    /// The cells whose property vectors are compact ranges, packed with their slot (`list_property_owners`).
    pub(super) fn slot_property_owners(&self) -> Vec<u64> {
        let mut slot_owners = Vec::with_capacity(self.property_owner_counts.0);
        let properties = &self.properties;
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(object) = slot.cell.as_ref().and_then(Cell::object)
                && properties.has_compact_range(object.properties(&self.extras_arena))
            {
                slot_owners.push(pack_offset_owner(
                    object.properties(&self.extras_arena).start_offset(),
                    index,
                ));
            }
        }
        slot_owners
    }
    pub(crate) fn should_full_collect(&self) -> bool {
        self.full_due
            || self.pacing().allocation_cap_reached(
                self.live_after_full,
                self.allocated_since_full(),
                self.pacing_state.cap_backoff,
            )
            || self.pacing().program_growth_reached(
                self.reclaimable_program_bytes_after_full,
                self.reclaimable_program_bytes_since_full,
            )
            || self.pacing().arena_growth_reached(
                self.properties.settled_values(),
                self.properties.occupied_values(),
            )
    }
    /// Charges a reclaimable program (dynamic code: `eval`, `new Function`, scripts) of
    /// `bytes` (`ProgramFootprint`) as old growth of the programs the last full collection
    /// kept: only a full collection finds a program unreferenced and reclaims it, and minor
    /// collections, which free the heap garbage that made it, never would. Without it, a loop
    /// of `new Function` under Throughput ran two full collections in 80K programs and held
    /// every program. Measured against the programs that stay (`ProgramStore::
    /// settled_reclaimable_bytes`), a large program a process keeps raises its own threshold,
    /// while a stream of short-lived ones keeps the minimum.
    pub(crate) fn charge_reclaimable_program(&mut self, bytes: usize) {
        /// The least program footprint since the last full collection that makes one due on
        /// charge. Distinct from `pacing::PACING_MINIMUM_PROGRAM_GROWTH`, the floor
        /// `should_full_collect` checks through the pacing table on each query.
        const CHARGE_MINIMUM_PROGRAM_GROWTH: usize = 256 << 10;
        self.reclaimable_program_bytes_since_full = self
            .reclaimable_program_bytes_since_full
            .saturating_add(bytes);
        // Programs die without allocating on the heap: once as much program as the last full
        // collection kept has come since, a full collection is due by itself, or a code-load
        // loop keeps every dead program until heap allocation happens to make one
        // (octane-code-load: no full collection in a run). Against what was kept, programs
        // that all stay (one live function per eval) make it due ever less often.
        if self.reclaimable_program_bytes_since_full
            >= self
                .reclaimable_program_bytes_after_full
                .max(CHARGE_MINIMUM_PROGRAM_GROWTH)
        {
            self.full_due = true;
            self.request_collection();
        }
    }
    /// Whether a collection requested as `full` traces and sweeps the whole heap. Records
    /// and legacy cells share one generation rule: survivors of their `promotion_age`-th
    /// minor collection, or of a full one, stay marked (old), the write barriers log old
    /// owners they write, and a minor traces roots, that log and the old owners of what an
    /// earlier minor left young (`carried_owners`) only.
    /// Whether this full collection traces closure environments through their reads
    /// (`live_at_environment_trim`).
    pub(super) fn environment_trim_due(&self) -> bool {
        self.live_at_environment_trim.is_none_or(|trimmed| {
            self.live_after_full >= trimmed.saturating_add(ENVIRONMENT_TRIM_GROWTH.of(trimmed))
        })
    }
    /// After a sweep: a prototype it freed may have its record reused by an object no proof
    /// names, so the proofs made under the current `prototype_layout_epoch` retire. A dead
    /// object record's id is withheld from reuse instead, until `WITHHELD_PROTOTYPE_IDS` are;
    /// a sweep that freed no other prototype keeps the proofs.
    pub(super) fn retire_dead_prototypes(&mut self) {
        let mut died_subjects = Vec::new();
        let mut died_unrecorded = false;
        let mut withheld = 0;
        let mut prototypes = std::mem::take(&mut self.prototypes);
        prototypes.retain(|&(prototype, subject)| {
            let live = self.is_live(prototype);
            if !live {
                died_subjects.push(subject);
                // A dead object record's id is withheld instead: no object takes its
                // Value, so no proof can name another object by it, as a class
                // declared in a hot function leaves one dead prototype per call.
                match prototype.direct_object_index() {
                    Some(id) => withheld = self.object_records.withhold(id),
                    None => died_unrecorded = true,
                }
            }
            live
        });
        for subject in died_subjects {
            self.dependencies.release(subject);
        }
        self.prototypes = prototypes;
        let retire = died_unrecorded || withheld > WITHHELD_PROTOTYPE_IDS;
        if retire {
            // Every proof made under the old epoch, and every chain cell, retires, so the
            // withheld ids are free again: a proof may name a record (a receiver's prototype
            // link, a holder) its cell's subjects do not.
            advance_prototype_layout_epoch();
            self.dependencies.retire_layouts();
            self.object_records.release_withheld();
        }
    }
    /// After a full collection that swept `payload_before` payload bytes: returns the empty record
    /// pages (`RecordSpace::return_free_pages`), the whole pages of the property arena's released
    /// runs (`ValueArena::return_free_pages`), unused `SideArena`/`SlotArena` pages, idle slab
    /// capacity, and the allocator's free memory when freed enough.
    pub(super) fn return_freed_memory(&mut self, payload_before: usize) {
        for (family, _) in self.record_families_mut() {
            family.return_free_pages();
        }
        self.properties.return_free_pages();
        for (kind, arena) in self.side_arenas_mut() {
            arena.return_free_pages(kind.floor_elems());
        }
        self.slots
            .return_free_pages(&self.free_by_slab, &mut self.free_slabs);
        let slab_freed = self.trim_slabs_and_tables();
        let freed = payload_before
            .saturating_sub(self.payload_bytes)
            .saturating_add(slab_freed);
        if exceeds_trim_threshold(freed, payload_before) {
            release_freed_allocator_memory();
        }
    }

    /// After a minor collection that swept `payload_before` payload bytes: returns released arena
    /// pages (`ValueArena`, `SideArena`) and, when enough payload freed, empty `SlotArena` slabs,
    /// idle slab capacity, and allocator pages (`malloc_trim`). Record spaces stay warm for young
    /// allocation cursors.
    pub(super) fn return_minor_freed_memory(&mut self, payload_before: usize) {
        self.properties.return_free_pages();
        for (kind, arena) in self.side_arenas_mut() {
            arena.return_minor_free_pages(kind.floor_elems());
        }
        let freed = payload_before.saturating_sub(self.payload_bytes);
        if exceeds_trim_threshold(freed, payload_before) {
            self.slots
                .return_free_pages(&self.free_by_slab, &mut self.free_slabs);
            let _ = self.trim_slabs_and_tables();
            release_freed_allocator_memory();
        }
    }

    fn trim_slabs_and_tables(&mut self) -> usize {
        const MARK_STACK_TRIM_CAPACITY: usize = 4_096;
        let mut reclaimed = self.extras_arena.rare.trim()
            + self.promise_rare.trim()
            + self.environment_scopes.trim()
            + self.iterator_helpers.trim()
            + self.generators.trim()
            + self.string_parts.get_mut().trim()
            + self.string_atoms.trim();
        if self.mark_stack.is_empty() && self.mark_stack.capacity() > MARK_STACK_TRIM_CAPACITY {
            let before = self.mark_stack.capacity();
            self.mark_stack.shrink_to(MARK_STACK_TRIM_CAPACITY);
            reclaimed += before.saturating_sub(self.mark_stack.capacity()) * size_of::<Value>();
        }
        reclaimed
    }
}

fn exceeds_trim_threshold(freed: usize, payload_before: usize) -> bool {
    let share_freed = freed >= FREED_TRIM_SHARE_MIN_BYTES
        && freed.saturating_mul(FREED_TRIM_SHARE_FRACTION) > payload_before;
    freed > FREED_TRIM_BYTES || share_freed
}

/// Returns the allocator's free memory to the kernel. Quench's small-object allocator, where it
/// is the global allocator, releases its empty pages and ages its kept large blocks
/// (`quench_alloc::release_empty_pages`; paced by its own purge delay). Glibc's free heap is
/// trimmed too (`malloc_trim`): it serves every block past the small classes, which the
/// allocator's purge does not reach.
pub(super) fn release_freed_allocator_memory() {
    quench_alloc::release_empty_pages();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim` only advises the kernel about free allocator memory.
    unsafe {
        libc::malloc_trim(0);
    }
}
/// Orders packed owner keys by arena offset in linear time. Offsets are distinct arena
/// positions, so stable passes over the offset half give a full ordering.
#[cfg(test)]
pub(super) fn sort_by_unique_offset(keys: &mut Vec<u64>) {
    let buckets = 1usize << OFFSET_RADIX_BITS;
    let mask = (buckets - 1) as u64;
    let mut scratch = vec![0; keys.len()];
    let mut counts = vec![0usize; buckets + 1];
    for pass in 0..OFFSET_RADIX_PASSES {
        let shift = OWNER_KEY_HALF_BITS + pass * OFFSET_RADIX_BITS;
        counts.fill(0);
        for key in keys.iter() {
            counts[((key >> shift) & mask) as usize + 1] += 1;
        }
        for bucket in 0..buckets {
            counts[bucket + 1] += counts[bucket];
        }
        for key in keys.iter() {
            let bucket = ((key >> shift) & mask) as usize;
            scratch[counts[bucket]] = *key;
            counts[bucket] += 1;
        }
        std::mem::swap(keys, &mut scratch);
    }
}
/// The store into a narrow run: a narrow value in place; another value widens the run first,
/// unless `layout` declines it (false).
pub(super) fn store_narrow_run(
    data: &mut Object,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    slot: usize,
    value: Value,
    layout: PropertyStoreLayout,
) -> bool {
    match value.to_narrow() {
        // SAFETY: as above.
        Some(narrow) => unsafe { properties.narrow_set(data.properties(extras), slot, narrow) },
        None if layout != PropertyStoreLayout::MayWiden => return false,
        None => {
            let wide = properties.widen_for_value(data.properties(extras));
            data.set_properties(wide, properties, extras, elements);
            // SAFETY: as above; the widened run holds every slot.
            unsafe { properties.set_unchecked(data.properties(extras), slot, value) };
        }
    }
    true
}
