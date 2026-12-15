//! Memory policy, promotion age, test probes, and the walks over cells and prototypes.

use quench_rows::ShapeId;

use super::*;
use quench_edge::ShapeId;

impl Heap {
    /// Selects the memory policy at startup, before the first collection: the next
    /// collection runs after the policy's young minimum, and pacing follows its table.
    pub(crate) fn set_memory_policy(&mut self, policy: MemoryPolicy) {
        debug_assert_eq!(
            self.collections, 0,
            "the memory policy is chosen at startup"
        );
        self.memory_policy = policy;
        self.max_threshold = 0;
        self.set_young_budget(self.pacing().minimum_young);
        self.external_collection_budget = self.pacing().minimum_external_budget;
    }
    #[inline]
    pub fn memory_policy(&self) -> MemoryPolicy {
        self.memory_policy
    }
    #[inline]
    pub(super) fn pacing(&self) -> pacing::GenerationalPacing {
        self.memory_policy.pacing().sized(&self.pacing_state)
    }
    /// The minor collections a young cell or record survives before it is old: the policy's
    /// (`GenerationalPacing::promotion_age`). It may change between collections: every minor
    /// collection frees or promotes the aged survivors it finds.
    pub(crate) fn promotion_age(&self) -> PromotionAge {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(age) = self.promotion_age_for_test {
            return age;
        }
        self.pacing_state.promotion_age(&self.pacing())
    }
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn set_promotion_age_for_test(&mut self, age: PromotionAge) {
        self.promotion_age_for_test = Some(age);
    }
    /// Keep the complete allocation census available to ownership tests.
    /// Explicit collection remains available; only threshold collection stops.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn retain_allocations_for_test(&mut self) {
        self.collect_at.set(usize::MAX);
    }

    #[cfg(test)]
    pub(crate) fn alloc_environment_record(&mut self, environment: EnvironmentRecord) -> Value {
        let EnvironmentRecord {
            parent,
            function,
            slots,
            scope,
        } = environment;
        self.alloc_environment(parent, function, slots, scope).0
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn environment_count_for_test(&self) -> usize {
        self.environment_records.live_count()
    }

    #[cfg(test)]
    pub(crate) fn occupied_cell_count_for_test(&self) -> usize {
        self.slots.iter().filter(|slot| slot.cell.is_some()).count()
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn root_count_for_test(&self) -> usize {
        self.roots.values().count()
    }

    /// Direct records exist. They are swept only serially, and a minor collection traces
    /// them only serially; a full collection may mark them in parallel (`parallel_mark`).
    #[inline]
    pub(super) fn has_direct_records(&self) -> bool {
        self.record_families()
            .iter()
            .any(|(family, _)| family.live_count() > 0)
    }

    /// How this collection marks in parallel, if it does: a full collection, or a minor one
    /// of a heap without records, once the live slots and records reach
    /// `PARALLEL_MARK_MINIMUM_CELLS`, on a host whose pool has workers.
    pub(super) fn parallel_mark<'a>(
        &self,
        object_roots: Option<&'a ParallelObjectRootTrace<'a>>,
    ) -> Option<parallel_mark::ParallelMark<'a>> {
        let traces_records_in_parallel =
            self.collection_state == CollectionState::FullMarking || !self.has_direct_records();
        let forced = self.parallel_mark_forced();
        if !traces_records_in_parallel || !forced && self.live_slots() < PARALLEL_MARK_MINIMUM_CELLS
        {
            return None;
        }
        let round_minimum = if forced {
            0
        } else {
            PARALLEL_MARK_SPLIT_THRESHOLD
        };
        parallel_mark::parallel_mark_pool().map(|pool| parallel_mark::ParallelMark {
            pool,
            object_roots,
            round_minimum,
        })
    }

    /// Makes every collection whose kind may mark in parallel (`parallel_mark`) do so, in
    /// rounds of any size, whatever the heap's size: small test heaps then cover the rounds
    /// and the work workers leave to the collector.
    #[cfg(test)]
    pub(crate) fn force_parallel_mark_for_test(&mut self) {
        self.parallel_mark_forced = true;
    }

    #[inline]
    pub(super) fn parallel_mark_forced(&self) -> bool {
        #[cfg(test)]
        return self.parallel_mark_forced;
        #[cfg(not(test))]
        false
    }
}

impl Heap {
    /// Record and payload bytes occupied now: live plus unswept garbage before a sweep.
    #[inline]
    pub(super) fn occupied_resident_bytes(&mut self) -> usize {
        let payload = self.payload_bytes;
        self.record_families_mut()
            .iter()
            .map(|(family, _)| family.occupied_bytes())
            .sum::<usize>()
            + payload
    }

    /// Every live await state, in its record or in a slot.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn for_each_await_state(&mut self, mut visit: impl FnMut(&AwaitState)) {
        self.await_records.for_each_live(|_, state| visit(state));
        self.for_each_cell(|cell| {
            if let Cell::AwaitState(state) = cell {
                visit(state);
            }
        });
    }

    /// Visits every cell in the slot heap.
    #[inline]
    pub(crate) fn for_each_cell(&mut self, mut visit: impl FnMut(&Cell)) {
        for (_, slab) in self.slots.slabs_mut() {
            for slot in slab.iter() {
                if let Some(cell) = &slot.cell {
                    visit(cell);
                }
            }
        }
    }

    /// Visits the elements of every Wasm table in the slot heap, mutably: the same walk as
    /// `for_each_cell`, for the writers that rewrite rows (`WasmTableElements::refresh_bodies`).
    #[inline]
    pub fn for_each_wasm_table_mut(&mut self, mut visit: impl FnMut(&mut WasmTableElements)) {
        for (_, slab) in self.slots.slabs_mut() {
            for slot in slab.iter_mut() {
                if let Some(Cell::WasmTable { elements, .. }) = &mut slot.cell {
                    visit(elements);
                }
            }
        }
    }

    /// The slots nothing holds: the free bitmaps' bits and the bits of the claimed word not yet
    /// taken (`bump_bits`). Derived from those bits, so no count is kept beside them.
    pub(crate) fn free_slots(&self) -> usize {
        self.bump_bits.count_ones() as usize
            + self
                .free_by_slab
                .iter()
                .map(FreeSlotBitmap::len)
                .sum::<usize>()
    }

    /// The slots that hold a cell.
    #[inline]
    pub(crate) fn occupied_slots(&self) -> usize {
        self.slots.len() - self.free_slots()
    }

    #[inline]
    pub(crate) fn live_slots(&self) -> usize {
        self.occupied_slots() + self.live_records()
    }

    /// The live records of every record family (`record_families`): the one enumeration the
    /// live counts add to the occupied slots (`live_slots`, restored pacing).
    #[inline]
    pub(super) fn live_records(&self) -> usize {
        self.record_families()
            .iter()
            .map(|(family, _)| family.live_count())
            .sum::<usize>()
    }

    /// The registered prototypes, direct objects, of exact shape `shape`; none where the
    /// registry does not know every prototype.
    pub(crate) fn prototypes_of_shape(&self, shape: ShapeId) -> impl Iterator<Item = Value> + '_ {
        self.prototypes
            .iter()
            .map(|(prototype, _)| *prototype)
            .filter(move |prototype| {
                prototype.direct_object_index().is_some()
                    && self
                        .object(*prototype)
                        .is_some_and(|object| object.exact_shape() == shape)
            })
    }

    /// Marks the object `object`'s values as held by code (`Object::mark_constant`): its next
    /// value write or layout change retires the readers subscribed under its exact shape and
    /// clears the mark. No extras are made, so once written it takes every fast store again
    /// (a prototype mark's extras would keep it off them for good). `None` for a non-object.
    #[inline]
    pub(crate) fn mark_own_constant(&mut self, object: Value) -> Option<()> {
        self.object_mutation(object)?.mark_constant();
        Some(())
    }

    #[inline]
    pub fn mark_prototype(&mut self, prototype: Value) {
        if prototype.is_null() {
            return;
        }
        if !self.marked_prototypes.contains(&Some(prototype)) {
            self.mark_new_prototype(prototype);
        }
    }

    /// `mark_prototype` of a prototype other than the one it marked last.
    #[inline(never)]
    pub(super) fn mark_new_prototype(&mut self, prototype: Value) {
        // A prototype marked and watched before, as most allocations' prototypes are, only
        // takes the recent entry when its run is still wide: no exclusive access, which
        // widens and barriers.
        if self.object(prototype).is_some_and(|object| {
            object.was_used_as_prototype(&self.extras_arena)
                && object.watched_subject(&self.extras_arena).is_some()
                && !object.properties(&self.extras_arena).is_narrow()
        }) {
            self.marked_prototypes.rotate_right(1);
            self.marked_prototypes[0] = Some(prototype);
            return;
        }
        let Some(unwatched) = self
            .prototype_object_mut(prototype)
            .map(|(object, extras, _)| object.watched_subject(extras).is_none())
        else {
            return;
        };
        // A prototype marked without a subject (newly, or in a restored heap, whose
        // prototypes watch nothing) takes one, which its extras keep.
        let watch = unwatched.then(|| self.dependencies.watch());
        let subject = watch.as_ref().and_then(dependencies::Watch::subject);
        let (object, extras, elements) = self
            .prototype_object_mut(prototype)
            .expect("the prototype just read");
        object.mutation(extras, elements).mark_as_prototype();
        if let Some(watch) = watch {
            object.watch_as(extras, elements, watch);
        }
        if let Some(subject) = subject {
            self.prototypes.push((prototype, subject));
        }
        self.marked_prototypes.rotate_right(1);
        self.marked_prototypes[0] = Some(prototype);
    }

    /// The object `mark_prototype` marks: a record's, or a cell's.
    #[inline]
    pub(super) fn prototype_object_mut(
        &mut self,
        prototype: Value,
    ) -> Option<(&mut Object, &mut ExtrasArena, &mut ElementArena)> {
        // A flag, not an edge: no write barrier for record prototypes.
        match prototype.direct_object_index() {
            // SAFETY: direct-object Values name live records; `&mut self` is exclusive.
            Some(record_id) => {
                let object = unsafe { self.object_records.get_live_mut_unbarriered(record_id) };
                // A prototype takes extras (`Object::mark_as_prototype`), which hold wide runs.
                access::widen_narrow_run(object, &mut self.properties, &mut self.extras_arena, &mut self.element_arena);
                Some((object, &mut self.extras_arena, &mut self.element_arena))
            }
            // A cell's object (a function marked as a constructor's dependency) widens as well.
            None => {
                let (object, properties, extras, elements) = self.object_arenas_mut(prototype)?;
                access::widen_narrow_run(object, properties, extras, elements);
                Some((object, extras, elements))
            }
        }
    }

    /// The proofs that rely on prototypes' layouts (`dependencies`).
    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn dependencies(&self) -> &dependencies::Dependencies {
        &self.dependencies
    }

    #[quench_macros::test_visible]
    #[inline]
    pub(crate) fn dependencies_mut(&mut self) -> &mut dependencies::Dependencies {
        &mut self.dependencies
    }
}
