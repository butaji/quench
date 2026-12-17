//! The record sweeps of a stopped collection: each record family frees its dead records and lists
//! the survivors that a compaction or the young-run evacuation after the sweep needs
//! (`collect_sweep`). The strings sweep beside them on a pool worker (`StoppedStringSweep`).

use super::collection_entries::{CollectionArenas, release_entries};
use super::element_arena::ElementArena;
use super::*;
use crate::vm::activation::GeneratorRecord;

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

/// The mode of a record sweep, and what the arena and the narrow pass carry into it.
#[derive(Clone, Copy)]
pub(super) struct SweepFlags {
    pub(super) full: bool,
    pub(super) age: PromotionAge,
    pub(super) compacts: bool,
    /// Whether a function's own properties took a young run since the last sweep.
    pub(super) young_function_runs: bool,
    /// The young range of the property arena before any record is swept.
    pub(super) young_runs: crate::value_vec::YoungRuns,
}

/// The record spaces and ledgers a stopped sweep borrows, apart from the string spaces it runs
/// beside (`StoppedStringSweep`).
pub(super) struct StoppedRecordSweep<'a> {
    pub(super) flags: SweepFlags,
    pub(super) object_records: &'a mut ObjectRecordSpace,
    pub(super) function_records: &'a mut FunctionRecordSpace,
    pub(super) promise_records: &'a mut PromiseRecordSpace,
    pub(super) await_records: &'a mut AwaitRecordSpace,
    pub(super) v128_records: &'a mut V128RecordSpace,
    pub(super) iterator_records: &'a mut IteratorRecordSpace,
    /// The helper states and generator records the iterator records own by id: a dead
    /// iterator releases its ids here.
    pub(super) iterator_helpers: &'a mut Slab<Box<IteratorHelper>>,
    pub(super) generators: &'a mut Slab<Box<GeneratorRecord>>,
    pub(super) collection_records: &'a mut CollectionRecordSpace,
    pub(super) collection_arenas: &'a mut CollectionArenas,
    pub(super) array_records: &'a mut ArrayRecordSpace,
    pub(super) properties: &'a mut ValueArena,
    /// The object extras records and rare extras a dead object releases (`release_storage`).
    pub(super) extras: &'a mut ExtrasArena,
    /// The element runs a dead array releases its owner of (`ArrayObject::release_owned`).
    pub(super) elements: &'a mut ElementArena,
    pub(super) payload_bytes: &'a mut usize,
    pub(super) live_payload_bytes: &'a mut usize,
    pub(super) abandoned_contexts: &'a mut AbandonedHostContexts,
    /// The rare parts of promises, which a dead promise's record frees.
    pub(super) promise_rare: &'a mut PromiseRareTable,
    pub(super) lists: &'a mut SweepLists,
}

/// Lists a surviving object's owner for the compaction or the young evacuation its property run asks for.
fn list_object_survivor(
    lists: &mut SweepLists,
    flags: SweepFlags,
    extras: &ExtrasArena,
    record_id: RecordId,
    object: &Object,
) {
    if flags.compacts && object.properties(extras).has_compact_range() {
        lists.direct_property_owners.push((
            object.properties(extras).start_offset(),
            Value::direct_object(record_id),
        ));
    } else if flags.young_runs.hold(object.properties(extras)) {
        note_young_owner(
            &mut lists.young_owners,
            object.properties(extras).start_offset(),
            YoungOwner::Object(record_id),
        );
    }
}

impl StoppedRecordSweep<'_> {
    /// Sweeps every record family, in the order the sweep has always taken them. Returns the live
    /// count of all of them.
    pub(super) fn sweep_all(&mut self) -> usize {
        let SweepFlags { full, age, .. } = self.flags;
        let (object_live, _) = self.sweep_objects();
        let (function_live, _) = self.sweep_functions();
        let (promise_live, _) = self.sweep_promises();
        let (await_live, _) = self.await_records.sweep(full, age, false, |_| {});
        let (v128_live, _) = self.v128_records.sweep(full, age, false, |_| {});
        let (iterator_live, _) = self.sweep_iterators();
        let (collection_live, _) = self.sweep_collections();
        let (array_live, _) = self.sweep_array_records();
        object_live
            + function_live
            + promise_live
            + await_live
            + v128_live
            + iterator_live
            + collection_live
            + array_live
    }

    fn release_dead_extras(
        &mut self,
        dead: Vec<super::side_arena::ArenaId<super::extras_arena::ExtrasRecord>>,
    ) {
        for id in dead {
            release_extras_record(id, self.extras, self.elements);
        }
    }

    /// The object records. A dead object's storage is released in place; a survivor lists its
    /// property run's owner for a compaction, or for the evacuation of its young run.
    fn sweep_objects(&mut self) -> (usize, usize) {
        let flags = self.flags;
        // A dead object's extras record and its element run are released once the sweep has listed
        // the survivors, which read the extras arena while it runs.
        let mut dead = Vec::new();
        let dispose = |_record_id: RecordId, object: &Object| {
            object.release_values(self.properties, self.extras);
            dead.extend(object.extras_id());
            false
        };
        let counts = self.object_records.sweep_disposing(
            flags.full,
            flags.age,
            records::sweep_support::objects_visited(flags.young_runs, flags.compacts),
            dispose,
            |record| match record {
                RecordSweep::Keep(record_id, object) => {
                    list_object_survivor(self.lists, flags, self.extras, record_id, object);
                }
                // Released in place: dropping it frees its extras.
                RecordSweep::Dead(..) => {}
            },
        );
        self.release_dead_extras(dead);
        counts
    }

    /// The function records, which take a young run of their own properties
    /// (`Heap::finished_run_object`) as well: their survivors are listed when they do.
    fn sweep_functions(&mut self) -> (usize, usize) {
        let flags = self.flags;
        let mut dead = Vec::new();
        let counts = self.function_records.sweep(
            flags.full,
            flags.age,
            flags.full || flags.compacts || flags.young_function_runs,
            |record| match record {
                RecordSweep::Keep(record_id, function) => {
                    if flags.compacts && function.object.properties(self.extras).has_compact_range()
                    {
                        self.lists.direct_property_owners.push((
                            function.object.properties(self.extras).start_offset(),
                            Value::direct_function(record_id),
                        ));
                    } else if flags
                        .young_runs
                        .hold(function.object.properties(self.extras))
                    {
                        note_young_owner(
                            &mut self.lists.young_owners,
                            function.object.properties(self.extras).start_offset(),
                            YoungOwner::Function(record_id),
                        );
                    }
                }
                RecordSweep::Dead(_record_id, function) => {
                    self.properties
                        .release(function.object.properties(self.extras));
                    dead.extend(function.object.extras_id());
                }
            },
        );
        self.release_dead_extras(dead);
        counts
    }

    /// The promise records. A dead promise's continuation is abandoned before its storage goes.
    fn sweep_promises(&mut self) -> (usize, usize) {
        let SweepFlags {
            full,
            age,
            compacts,
            ..
        } = self.flags;
        let mut dead = Vec::new();
        let counts = self.promise_records.sweep(full, age, full, |record| match record {
            RecordSweep::Keep(record_id, promise) => {
                if compacts && promise.object.properties(self.extras).has_compact_range() {
                    self.lists.direct_property_owners.push((
                        promise.object.properties(self.extras).start_offset(),
                        Value::direct_promise(record_id),
                    ));
                }
            }
            RecordSweep::Dead(_record_id, promise) => {
                promise
                    .record
                    .release(self.promise_rare, self.abandoned_contexts);
                self.properties
                    .release_ordinary(promise.object.properties(self.extras));
                dead.extend(promise.object.extras_id());
            }
        });
        self.release_dead_extras(dead);
        counts
    }

    /// The iterator records, which list their compact property ranges for a compaction. A dead
    /// one releases its helper state and generator record.
    fn sweep_iterators(&mut self) -> (usize, usize) {
        let SweepFlags {
            full,
            age,
            compacts,
            ..
        } = self.flags;
        let mut dead = Vec::new();
        let counts = self.iterator_records.sweep(full, age, full, |record| match record {
            RecordSweep::Keep(record_id, iterator) => {
                if compacts && iterator.object.properties(self.extras).has_compact_range() {
                    self.lists.direct_property_owners.push((
                        iterator.object.properties(self.extras).start_offset(),
                        Value::direct_iterator(record_id),
                    ));
                }
            }
            RecordSweep::Dead(_record_id, iterator) => {
                self.properties
                    .release_ordinary(iterator.object.properties(self.extras));
                dead.extend(iterator.object.extras_id());
                // The ids name the slabs' boxes, which these drop with the ids released.
                self.iterator_helpers.remove(iterator.ext.helper);
                self.generators.remove(iterator.ext.generator);
            }
        });
        self.release_dead_extras(dead);
        counts
    }

    /// The collection records: a full sweep sums the payload of the survivors, and lists their
    /// compact property ranges for a compaction. A dead one returns its entries' runs to the arenas.
    fn sweep_collections(&mut self) -> (usize, usize) {
        let SweepFlags {
            full,
            age,
            compacts,
            ..
        } = self.flags;
        let mut dead = Vec::new();
        let counts = self.collection_records.sweep(full, age, full, |record| match record {
            RecordSweep::Keep(record_id, collection) => {
                if full {
                    *self.live_payload_bytes += collection.payload_bytes();
                }
                if compacts
                    && collection
                        .object
                        .properties(self.extras)
                        .has_compact_range()
                {
                    self.lists.direct_property_owners.push((
                        collection.object.properties(self.extras).start_offset(),
                        Value::direct_collection(record_id),
                    ));
                }
            }
            RecordSweep::Dead(_record_id, collection) => {
                self.properties
                    .release_ordinary(collection.object.properties(self.extras));
                dead.extend(collection.object.extras_id());
                release_entries(&collection.entries, self.collection_arenas);
            }
        });
        self.release_dead_extras(dead);
        counts
    }

    /// The array records. A dead array is moved out to the visit, which releases it; one owning
    /// nothing its release frees is forgotten, as a young array whose elements its young cycle
    /// takes back is.
    fn sweep_array_records(&mut self) -> (usize, usize) {
        let flags = self.flags;
        self.array_records.sweep_disposing(
            flags.full,
            flags.age,
            true,
            |_record_id: RecordId, array: &ArrayObject| !array.owns_nothing(),
            |record| match record {
                RecordSweep::Dead(_, array) => release_dead_array(
                    &array,
                    &mut *self.properties,
                    &mut *self.extras,
                    &mut *self.elements,
                    &mut *self.payload_bytes,
                ),
                kept => list_surviving_array(
                    &mut *self.lists,
                    &mut *self.live_payload_bytes,
                    flags,
                    &*self.extras,
                    &*self.elements,
                    kept,
                ),
            },
        )
    }
}

/// Releases a dead array: its property store, its backing's owner and its extras record, and the
/// bytes its payload ledger counted for it.
fn release_dead_array(
    array: &ArrayObject,
    properties: &mut ValueArena,
    extras: &mut ExtrasArena,
    elements: &mut ElementArena,
    payload_bytes: &mut usize,
) {
    *payload_bytes = payload_bytes.saturating_sub(array_payload_bytes(array, extras, elements));
    properties.release_ordinary(array.properties(extras));
    array.release_owned(extras, elements);
}

/// Lists a surviving array for the phases after the sweep: its young element run, its narrowable
/// elements (a full sweep's), and its compact property range. A full sweep also sums its payload.
/// A dead array is released in place by its disposal, so it lists nothing.
fn list_surviving_array(
    lists: &mut SweepLists,
    live_payload_bytes: &mut usize,
    flags: SweepFlags,
    extras: &impl ExtrasRead,
    arena: &impl RunRead<HeaderView>,
    record: RecordSweep<'_, ArrayObject>,
) {
    let RecordSweep::Keep(record_id, array) = record else {
        return;
    };
    if flags.full {
        *live_payload_bytes += array_payload_bytes(array, extras, arena);
    }
    if let Some(elements) = array.elements_if_backed(extras) {
        if elements.is_young(arena) {
            lists.young_arrays.push(record_id);
        } else if flags.full && elements.may_narrow(arena) {
            lists.narrowable_arrays.push(record_id);
        }
    }
    if flags.compacts && array.properties(extras).has_compact_range() {
        lists.direct_property_owners.push((
            array.properties(extras).start_offset(),
            Value::direct_array(record_id),
        ));
    }
}
