
use super::*;
use quench_edge::ShapeId;

/// The record spaces and slots that own property vectors, borrowed apart from the property
/// arena so an owner's vector can be compacted in place.
struct PropertyOwnerSpaces<'a> {
    object_records: &'a mut ObjectRecordSpace,
    array_records: &'a mut ArrayRecordSpace,
    function_records: &'a mut FunctionRecordSpace,
    promise_records: &'a mut PromiseRecordSpace,
    iterator_records: &'a mut IteratorRecordSpace,
    collection_records: &'a mut CollectionRecordSpace,
    slots: &'a mut SlotArena,
}

impl PropertyOwnerSpaces<'_> {
    /// The object that owns the property vector of `owner`, which is live during compaction.
    fn owner_object(&mut self, owner: Value) -> &mut Object {
        let object = if let Some(record_id) = owner.direct_object_index() {
            // SAFETY: direct owners were collected from live marked records.
            Some(unsafe { self.object_records.get_live_mut_unbarriered(record_id) })
        } else if let Some(record_id) = owner.direct_array_index() {
            // SAFETY: array owners were collected from live array records.
            Some(&mut **unsafe { self.array_records.get_live_mut_unbarriered(record_id) })
        } else if let Some(record_id) = owner.direct_function_index() {
            // SAFETY: function owners were collected from live function records.
            Some(&mut unsafe { self.function_records.get_live_mut_unbarriered(record_id) }.object)
        } else if let Some(record_id) = owner.direct_promise_index() {
            // SAFETY: promise owners were collected from live promise records.
            Some(&mut unsafe { self.promise_records.get_live_mut_unbarriered(record_id) }.object)
        } else if let Some(record_id) = owner.direct_iterator_index() {
            // SAFETY: iterator owners were collected from live iterator records.
            Some(&mut unsafe { self.iterator_records.get_live_mut_unbarriered(record_id) }.object)
        } else if let Some(record_id) = owner.direct_collection_index() {
            // SAFETY: collection owners were collected from live collection records.
            Some(&mut unsafe { self.collection_records.get_live_mut_unbarriered(record_id) }.object)
        } else {
            owner
                .legacy_heap_index()
                .and_then(|index| self.slots.get_mut(index as usize))
                .and_then(|slot| slot.cell.as_mut())
                .and_then(Cell::object_mut)
        };
        object.expect("property owner remains live during compaction")
    }
}

impl Heap {
    /// Moves every live object to its compacted shape, and registers the compacted table:
    /// each shape's length and parent (a parent precedes its children), its slot owners, and
    /// their representations joined anew from the values live objects hold.
    pub(crate) fn remap_live_object_shapes(
        &mut self,
        mapping: &[Option<ShapeId>],
        layouts: &[(usize, Option<(ShapeId, usize)>)],
    ) {
        self.dependencies_mut().retire_all(); // renumbered ids; shape readers reset below
        self.renumber_live_shapes(mapping);
        self.register_shape_layouts(layouts);
    }

    /// Renumbers the shape of every live object, array, function, promise, iterator,
    /// collection and slot object through `mapping`.
    fn renumber_live_shapes(&mut self, mapping: &[Option<ShapeId>]) {
        self.object_records.for_each_live_mut(|_, object| {
            object.renumber_shape(remapped(mapping, object.shape()));
        });
        self.array_records.for_each_live_mut(|_, array| {
            let shape = remapped(mapping, array.shape());
            array.renumber_shape(shape);
        });
        self.function_records.for_each_live_mut(|_, function| {
            function.object.renumber_shape(remapped(mapping, function.object.shape()));
        });
        self.promise_records.for_each_live_mut(|_, promise| {
            promise.object.renumber_shape(remapped(mapping, promise.object.shape()));
        });
        self.iterator_records.for_each_live_mut(|_, iterator| {
            iterator.object.renumber_shape(remapped(mapping, iterator.object.shape()));
        });
        self.collection_records.for_each_live_mut(|_, collection| {
            collection.object.renumber_shape(remapped(mapping, collection.object.shape()));
        });
        for slot in self.slots.iter_mut() {
            let Some(object) = slot.cell.as_mut().and_then(Cell::object_mut) else {
                continue;
            };
            object.renumber_shape(remapped(mapping, object.shape()));
        }
    }

    /// The records whose property vectors are compact ranges, with their range offset (`list_property_owners`).
    pub(super) fn direct_property_owners(&self) -> Vec<(usize, Value)> {
        let mut direct_owners = Vec::with_capacity(self.property_owner_counts.1);
        self.object_records.for_each_live(|record_id, object| {
            push_compact_owner(
                &mut direct_owners,
                object.properties(&self.extras_arena),
                record_id,
                Value::direct_object,
            );
        });
        self.function_records.for_each_live(|record_id, function| {
            push_compact_owner(
                &mut direct_owners,
                function.object.properties(&self.extras_arena),
                record_id,
                Value::direct_function,
            );
        });
        self.push_wrapper_owners(&mut direct_owners);
        self.array_records.for_each_live(|record_id, array| {
            push_compact_owner(
                &mut direct_owners,
                array.properties(&self.extras_arena),
                record_id,
                Value::direct_array,
            );
        });
        direct_owners
    }
    /// The compact owners among promise, iterator and collection records, which wrap an object
    /// of their own.
    fn push_wrapper_owners(&self, direct_owners: &mut Vec<(usize, Value)>) {
        self.promise_records.for_each_live(|record_id, promise| {
            push_compact_owner(
                direct_owners,
                promise.object.properties(&self.extras_arena),
                record_id,
                Value::direct_promise,
            );
        });
        self.iterator_records.for_each_live(|record_id, iterator| {
            push_compact_owner(
                direct_owners,
                iterator.object.properties(&self.extras_arena),
                record_id,
                Value::direct_iterator,
            );
        });
        self.collection_records
            .for_each_live(|record_id, collection| {
                push_compact_owner(
                    direct_owners,
                    collection.object.properties(&self.extras_arena),
                    record_id,
                    Value::direct_collection,
                );
            });
    }
    /// Every arena owner with its range offset, in offset order.
    pub(super) fn compaction_owners(
        slot_owners: Vec<u64>,
        direct_owners: Vec<(usize, Value)>,
    ) -> Vec<(usize, Value)> {
        let mut owners = Vec::with_capacity(slot_owners.len() + direct_owners.len());
        owners.extend(slot_owners.into_iter().map(|key| {
            let offset = (key >> u32::BITS) as usize;
            let owner = owner_of_packed(key) as u32;
            (offset, Value::heap(owner))
        }));
        owners.extend(direct_owners);
        owners.sort_unstable_by_key(|(offset, _)| *offset);
        owners
    }
    /// Slide every live arena range down over released ones, in offset order.
    /// `objects` holds each live arena owner packed with its range offset.
    pub(super) fn compact_property_arena(
        &mut self,
        slot_owners: Vec<u64>,
        direct_owners: Vec<(usize, Value)>,
    ) {
        if !self.properties.compaction_due() {
            return;
        }
        let owners = Self::compaction_owners(slot_owners, direct_owners);
        let mut target = 0;
        let mut spaces = PropertyOwnerSpaces {
            object_records: &mut self.object_records,
            array_records: &mut self.array_records,
            function_records: &mut self.function_records,
            promise_records: &mut self.promise_records,
            iterator_records: &mut self.iterator_records,
            collection_records: &mut self.collection_records,
            slots: &mut self.slots,
        };
        let properties = &mut self.properties;
        let extras = &mut self.extras_arena;
        let elements = &mut self.element_arena;
        for (_, owner) in owners {
            let object = spaces.owner_object(owner);
            let mut vector = object.properties(extras);
            // A plain object's values may take a narrow run (`value_vec::NARROW_FORM`).
            let narrows = Self::compacts_narrow(owner, object);
            target += properties.compact_vector(&mut vector, target, narrows);
            object.set_properties(vector, properties, extras, elements);
        }
        properties.finish_compaction(target);
    }
}

/// Pushes `record_id`'s owner, built by `direct`, with its range offset when its property
/// vector is a compact range.
fn push_compact_owner(
    owners: &mut Vec<(usize, Value)>,
    properties: ValueVec,
    record_id: u32,
    direct: fn(u32) -> Value,
) {
    if properties.has_compact_range() {
        owners.push((properties.start_offset(), direct(record_id)));
    }
}

/// The new id of a live object's shape, which compaction's `mapping` names (`rebuild_live_shapes`).
fn remapped(mapping: &[Option<ShapeId>], old: ShapeId) -> ShapeId {
    mapping[old.index()].expect("a live object's shape is renumbered")
}
