use super::*;

impl Heap {
    /// Moves every live object to its compacted shape, and registers the compacted table:
    /// each shape's length and parent (a parent precedes its children), its slot owners, and
    /// their representations joined anew from the values live objects hold.
    pub(crate) fn remap_live_object_shapes(
        &mut self,
        mapping: &[u32],
        layouts: &[(usize, Option<(u32, usize)>)],
    ) {
        self.dependencies_mut().retire_all(); // renumbered ids; shape readers reset below
        self.object_records.for_each_live_mut(|_, object| {
            let old_shape = object.shape() as usize;
            object.renumber_shape(mapping[old_shape]);
        });
        self.array_records.for_each_live_mut(|_, array| {
            let old_shape = array.shape() as usize;
            array.renumber_shape(mapping[old_shape]);
        });
        self.function_records.for_each_live_mut(|_, function| {
            let old_shape = function.object.shape() as usize;
            function.object.renumber_shape(mapping[old_shape]);
        });
        self.promise_records.for_each_live_mut(|_, promise| {
            let old_shape = promise.object.shape() as usize;
            promise.object.renumber_shape(mapping[old_shape]);
        });
        self.iterator_records.for_each_live_mut(|_, iterator| {
            let old_shape = iterator.object.shape() as usize;
            iterator.object.renumber_shape(mapping[old_shape]);
        });
        self.collection_records.for_each_live_mut(|_, collection| {
            let old_shape = collection.object.shape() as usize;
            collection.object.renumber_shape(mapping[old_shape]);
        });
        for slot in self.slots.iter_mut() {
            let Some(object) = slot.cell.as_mut().and_then(Cell::object_mut) else {
                continue;
            };
            let old_shape = object.shape() as usize;
            object.renumber_shape(mapping[old_shape]);
        }
        self.register_shape_layouts(layouts);
    }
    /// The records whose property vectors are compact ranges, with their range offset (`list_property_owners`).
    pub(super) fn direct_property_owners(&self) -> Vec<(usize, Value)> {
        let mut direct_owners = Vec::with_capacity(self.property_owner_counts.1);
        self.object_records.for_each_live(|record_id, object| {
            if object.properties().has_compact_range() {
                direct_owners.push((
                    object.properties().start_offset(),
                    Value::direct_object(record_id),
                ));
            }
        });
        self.function_records.for_each_live(|record_id, function| {
            if function.object.properties().has_compact_range() {
                direct_owners.push((
                    function.object.properties().start_offset(),
                    Value::direct_function(record_id),
                ));
            }
        });
        self.promise_records.for_each_live(|record_id, promise| {
            if promise.object.properties().has_compact_range() {
                direct_owners.push((
                    promise.object.properties().start_offset(),
                    Value::direct_promise(record_id),
                ));
            }
        });
        self.iterator_records.for_each_live(|record_id, iterator| {
            if iterator.object.properties().has_compact_range() {
                direct_owners.push((
                    iterator.object.properties().start_offset(),
                    Value::direct_iterator(record_id),
                ));
            }
        });
        self.collection_records
            .for_each_live(|record_id, collection| {
                if collection.object.properties().has_compact_range() {
                    direct_owners.push((
                        collection.object.properties().start_offset(),
                        Value::direct_collection(record_id),
                    ));
                }
            });
        self.array_records.for_each_live(|record_id, array| {
            if array.properties().has_compact_range() {
                direct_owners.push((
                    array.properties().start_offset(),
                    Value::direct_array(record_id),
                ));
            }
        });
        direct_owners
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
        #[cfg(feature = "profile-memory")]
        let before = self.properties.stats();
        let owners = Self::compaction_owners(slot_owners, direct_owners);
        let mut target = 0;
        let Self {
            object_records,
            array_records,
            function_records,
            promise_records,
            iterator_records,
            collection_records,
            slots,
            properties,
            narrow_runs,
            ..
        } = self;
        for (_, owner) in owners {
            let object = if let Some(record_id) = owner.direct_object_index() {
                // SAFETY: direct owners were collected from live marked records.
                Some(unsafe { object_records.get_live_mut_unbarriered(record_id) })
            } else if let Some(record_id) = owner.direct_array_index() {
                // SAFETY: array owners were collected from live array records.
                Some(&mut **unsafe { array_records.get_live_mut_unbarriered(record_id) })
            } else if let Some(record_id) = owner.direct_function_index() {
                // SAFETY: function owners were collected from live function records.
                Some(&mut unsafe { function_records.get_live_mut_unbarriered(record_id) }.object)
            } else if let Some(record_id) = owner.direct_promise_index() {
                // SAFETY: promise owners were collected from live promise records.
                Some(&mut unsafe { promise_records.get_live_mut_unbarriered(record_id) }.object)
            } else if let Some(record_id) = owner.direct_iterator_index() {
                // SAFETY: iterator owners were collected from live iterator records.
                Some(&mut unsafe { iterator_records.get_live_mut_unbarriered(record_id) }.object)
            } else if let Some(record_id) = owner.direct_collection_index() {
                // SAFETY: collection owners were collected from live collection records.
                Some(&mut unsafe { collection_records.get_live_mut_unbarriered(record_id) }.object)
            } else {
                owner
                    .legacy_heap_index()
                    .and_then(|index| slots.get_mut(index as usize))
                    .and_then(|slot| slot.cell.as_mut())
                    .and_then(Cell::object_mut)
            }
            .expect("property owner remains live during compaction");
            let mut vector = object.properties();
            // A plain object's values may take a narrow run (`value_vec::NARROW_FORM`).
            let narrows = Self::compacts_narrow(*narrow_runs, owner, object);
            target += properties.compact_vector(&mut vector, target, narrows);
            object.set_properties(vector, properties);
        }
        properties.finish_compaction(target);
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::Memory.on() {
            let after = properties.stats();
            eprintln!(
                "{{\"kind\":\"quench-property-compaction\",\"values_before\":{},\"values_after\":{},\"capacity_before\":{},\"capacity_after\":{},\"free_ranges_before\":{},\"free_ranges_after\":{}}}",
                before.0, after.0, before.1, after.1, before.2, after.2
            );
        }
    }
}
