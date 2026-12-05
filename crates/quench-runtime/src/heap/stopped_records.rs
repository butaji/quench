//! The record sweeps of a stopped collection: each record family frees its dead records and lists
//! the survivors that a compaction or the young-run evacuation after the sweep needs
//! (`collect_sweep`). The strings sweep beside them on a pool worker (`StoppedStringSweep`).

use super::*;

/// What the record sweeps list for the phases after them.
pub(super) struct SweepLists {
    /// The owners of compact property ranges, by start, which a compaction moves.
    pub(super) direct_property_owners: Vec<(usize, Value)>,
    /// The owners of young property runs, by start, whose survivors are evacuated.
    pub(super) young_owners: Vec<(usize, YoungOwner)>,
    /// The arrays whose young runs of elements survive.
    pub(super) young_arrays: Vec<RecordId>,
    /// The arrays whose elements may narrow (`narrow_elements`).
    pub(super) narrowable_arrays: Vec<RecordId>,
}

/// The record spaces and ledgers a stopped sweep borrows, apart from the string spaces it runs
/// beside (`StoppedStringSweep`).
pub(super) struct StoppedRecordSweep<'a> {
    pub(super) full: bool,
    pub(super) age: PromotionAge,
    pub(super) compacts: bool,
    /// Whether an interpreted run keeps narrow arrays (`narrow_runs`).
    pub(super) narrow_arrays: bool,
    /// Whether a function's own properties took a young run since the last sweep.
    pub(super) young_function_runs: bool,
    /// The young range of the property arena before any record is swept.
    pub(super) young_runs: crate::value_vec::YoungRuns,
    pub(super) object_records: &'a mut ObjectRecordSpace,
    pub(super) function_records: &'a mut FunctionRecordSpace,
    pub(super) promise_records: &'a mut PromiseRecordSpace,
    pub(super) await_records: &'a mut AwaitRecordSpace,
    pub(super) v128_records: &'a mut V128RecordSpace,
    pub(super) iterator_records: &'a mut IteratorRecordSpace,
    pub(super) collection_records: &'a mut CollectionRecordSpace,
    pub(super) array_records: &'a mut ArrayRecordSpace,
    pub(super) properties: &'a mut ValueArena,
    pub(super) payload_bytes: &'a mut usize,
    pub(super) live_payload_bytes: &'a mut usize,
    pub(super) abandoned_contexts: &'a mut AbandonedHostContexts,
    pub(super) sparse_arrays: &'a mut Option<Box<FxHashMap<Value, SparseElements>>>,
    #[cfg(feature = "profile-memory")]
    pub(super) memory_profile: &'a mut memory_profile::MemoryProfile,
    pub(super) lists: &'a mut SweepLists,
}

impl StoppedRecordSweep<'_> {
    /// Sweeps every record family, in the order the sweep has always taken them. Returns the live
    /// and freed counts of all of them.
    pub(super) fn sweep_all(&mut self) -> (usize, usize) {
        let (object_live, object_freed) = self.sweep_objects();
        let (function_live, function_freed) = self.sweep_functions();
        let (promise_live, promise_freed) = self.sweep_promises();
        let (await_live, await_freed) =
            self.await_records
                .sweep(self.full, self.age, false, |_| {});
        let (v128_live, v128_freed) = self.v128_records.sweep(self.full, self.age, false, |_| {});
        let (iterator_live, iterator_freed) = self.sweep_iterators();
        let (collection_live, collection_freed) = self.sweep_collections();
        let (array_live, array_freed) = self.sweep_arrays();
        (
            object_live
                + function_live
                + promise_live
                + await_live
                + v128_live
                + iterator_live
                + collection_live
                + array_live,
            object_freed
                + function_freed
                + promise_freed
                + await_freed
                + v128_freed
                + iterator_freed
                + collection_freed
                + array_freed,
        )
    }

    /// The object records. A dead object's storage is released in place; a survivor lists its
    /// property run's owner for a compaction, or for the evacuation of its young run.
    fn sweep_objects(&mut self) -> (usize, usize) {
        let (full, age, compacts, young_runs) =
            (self.full, self.age, self.compacts, self.young_runs);
        let dispose = |_record_id: RecordId, object: &Object| {
            #[cfg(feature = "profile-memory")]
            self.memory_profile.freed_record_cell(
                Value::direct_object(_record_id),
                self.properties.len(object.properties()),
            );
            object.release_storage(self.properties)
        };
        self.object_records.sweep_disposing(
            full,
            age,
            records::sweep_support::objects_visited(young_runs, compacts),
            dispose,
            |record| match record {
                RecordSweep::Keep(record_id, object) => {
                    if compacts && object.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            object.properties().start_offset(),
                            Value::direct_object(record_id),
                        ));
                    } else if young_runs.hold(object.properties()) {
                        note_young_owner(
                            &mut self.lists.young_owners,
                            object.properties().start_offset(),
                            YoungOwner::Object(record_id),
                        );
                    }
                }
                // Released in place: dropping it frees its extras.
                RecordSweep::Dead(..) => {}
            },
        )
    }

    /// The function records, which take a young run of their own properties
    /// (`Heap::finished_run_object`) as well: their survivors are listed when they do.
    fn sweep_functions(&mut self) -> (usize, usize) {
        let (full, age, compacts, young_runs) =
            (self.full, self.age, self.compacts, self.young_runs);
        let young_function_runs = self.young_function_runs;
        self.function_records.sweep(
            full,
            age,
            full || compacts || young_function_runs,
            |record| match record {
                RecordSweep::Keep(record_id, function) => {
                    if compacts && function.object.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            function.object.properties().start_offset(),
                            Value::direct_function(record_id),
                        ));
                    } else if young_runs.hold(function.object.properties()) {
                        note_young_owner(
                            &mut self.lists.young_owners,
                            function.object.properties().start_offset(),
                            YoungOwner::Function(record_id),
                        );
                    }
                }
                RecordSweep::Dead(_record_id, function) => {
                    #[cfg(feature = "profile-memory")]
                    let slots = self.properties.len(function.object.properties());
                    self.properties.release(function.object.properties());
                    #[cfg(feature = "profile-memory")]
                    self.memory_profile
                        .freed_record_cell(Value::direct_function(_record_id), slots);
                }
            },
        )
    }

    /// The promise records. A dead promise's continuation is abandoned before its storage goes.
    fn sweep_promises(&mut self) -> (usize, usize) {
        let (full, age, compacts) = (self.full, self.age, self.compacts);
        self.promise_records
            .sweep(full, age, full, |record| match record {
                RecordSweep::Keep(record_id, promise) => {
                    if compacts && promise.object.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            promise.object.properties().start_offset(),
                            Value::direct_promise(record_id),
                        ));
                    }
                }
                RecordSweep::Dead(_record_id, promise) => {
                    self.abandoned_contexts.abandon(&promise.record);
                    #[cfg(feature = "profile-memory")]
                    let slots = self.properties.len(promise.object.properties());
                    self.properties.release_ordinary(promise.object.properties());
                    #[cfg(feature = "profile-memory")]
                    self.memory_profile
                        .freed_record_cell(Value::direct_promise(_record_id), slots);
                }
            })
    }

    /// The iterator records, which list their compact property ranges for a compaction.
    fn sweep_iterators(&mut self) -> (usize, usize) {
        let (full, age, compacts) = (self.full, self.age, self.compacts);
        self.iterator_records
            .sweep(full, age, full, |record| match record {
                RecordSweep::Keep(record_id, iterator) => {
                    if compacts && iterator.object.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            iterator.object.properties().start_offset(),
                            Value::direct_iterator(record_id),
                        ));
                    }
                }
                RecordSweep::Dead(_record_id, iterator) => {
                    #[cfg(feature = "profile-memory")]
                    let slots = self.properties.len(iterator.object.properties());
                    self.properties.release_ordinary(iterator.object.properties());
                    #[cfg(feature = "profile-memory")]
                    self.memory_profile
                        .freed_record_cell(Value::direct_iterator(_record_id), slots);
                }
            })
    }

    /// The collection records: a full sweep sums the payload of the survivors, and lists their
    /// compact property ranges for a compaction.
    fn sweep_collections(&mut self) -> (usize, usize) {
        let (full, age, compacts) = (self.full, self.age, self.compacts);
        self.collection_records
            .sweep(full, age, full, |record| match record {
                RecordSweep::Keep(record_id, collection) => {
                    if full {
                        *self.live_payload_bytes += collection.entries.payload_bytes();
                    }
                    if compacts && collection.object.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            collection.object.properties().start_offset(),
                            Value::direct_collection(record_id),
                        ));
                    }
                }
                RecordSweep::Dead(_record_id, collection) => {
                    #[cfg(feature = "profile-memory")]
                    let slots = self.properties.len(collection.object.properties());
                    self.properties.release_ordinary(collection.object.properties());
                    #[cfg(feature = "profile-memory")]
                    self.memory_profile
                        .freed_record_cell(Value::direct_collection(_record_id), slots);
                }
            })
    }

    /// The array records. A dead array is released in place, and one owning nothing its drop
    /// frees is forgotten, as a young array whose elements its young cycle takes back is. The
    /// survivors list their young element runs, their narrowable elements and their compact
    /// property ranges.
    fn sweep_arrays(&mut self) -> (usize, usize) {
        let (full, age, compacts) = (self.full, self.age, self.compacts);
        let mut dead_arrays = Vec::new();
        let sparse = self.sparse_arrays.is_some();
        let dispose = |record_id: RecordId, array: &ArrayObject| {
            // An empty array without extras releases nothing (`ArrayObject::owns_nothing`).
            if !sparse && array.owns_nothing() && !cfg!(feature = "profile-memory") {
                return false;
            }
            *self.payload_bytes = self.payload_bytes.saturating_sub(array_payload_bytes(array));
            #[cfg(feature = "profile-memory")]
            self.memory_profile.freed_record_cell(
                Value::direct_array(record_id),
                self.properties.len(array.properties()),
            );
            self.properties.release_ordinary(array.properties());
            if sparse {
                dead_arrays.push(Value::direct_array(record_id));
            }
            array.needs_drop()
        };
        self.array_records
            .warm_before_drop(records::sweep_support::warm_array_elements);
        let swept = self.array_records.sweep_disposing(
            full,
            age,
            true,
            dispose,
            |record| match record {
                RecordSweep::Keep(record_id, array) => {
                    if full {
                        *self.live_payload_bytes += array_payload_bytes(array);
                    }
                    if array.elements().is_young() {
                        self.lists.young_arrays.push(record_id);
                    } else if full && self.narrow_arrays && array.elements().may_narrow() {
                        self.lists.narrowable_arrays.push(record_id);
                    }
                    if compacts && array.properties().has_compact_range() {
                        self.lists.direct_property_owners.push((
                            array.properties().start_offset(),
                            Value::direct_array(record_id),
                        ));
                    }
                }
                // Released in place: dropping it frees what it owns.
                RecordSweep::Dead(..) => {}
            },
        );
        self.forget_dead_sparse(dead_arrays);
        swept
    }

    /// Forgets the sparse elements of the dead arrays, and the sparse table once none is left.
    fn forget_dead_sparse(&mut self, dead_arrays: Vec<Value>) {
        if let Some(arrays) = self.sparse_arrays.as_mut() {
            for array in dead_arrays {
                arrays.remove(&array);
            }
            if arrays.is_empty() {
                *self.sparse_arrays = None;
            }
        }
    }
}
