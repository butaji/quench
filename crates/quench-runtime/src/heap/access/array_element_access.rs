//! Heap access: array element access.

use crate::heap::ArrayElements;
use super::*;
use crate::heap::ElementArena;
use crate::heap::mutation::Mutation;

impl Heap {
    /// The arena every array's element run lives in: the reads of `ArrayElements` take it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn element_arena(&self) -> &ElementArena {
        &self.element_arena
    }

    /// The element arena for a write: `ArrayElements::set` and `remove` take it mutably.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn element_arena_mut(&mut self) -> &mut ElementArena {
        &mut self.element_arena
    }

    /// `record_array_mut` for a store of `stored` into the array's elements.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn record_array_store_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.array_records.get_live_mut_storing(record_id, stored) })
    }

    /// `ArrayObject::replace_in_place` of the direct array `value` at `index`, for a value the
    /// write barrier passes unlogged (`unlogged_array_mutation`); `false` otherwise.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn replace_record_element_unlogged(
        &mut self,
        value: Value,
        index: usize,
        stored: Value,
    ) -> bool {
        self.unlogged_array_mutation(value, stored)
            .is_some_and(|mut edge| edge.replace_array_element_in_place(index, stored))
    }

    /// `array_mut` for a store of `stored` into the array's elements.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn array_store_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        if value.direct_array_index().is_some() {
            return self.record_array_store_mut(value, stored);
        }
        self.array_mut(value)
    }

    /// Gives `target` its own copy of `source`'s properties and releases the storage it held.
    /// Two objects never share arena storage: sweeping either would free the other's values.
    pub(crate) fn copy_property_storage(&mut self, source: &Object, target: Value) -> bool {
        self.admit_object_contents(source);
        let (source_properties, source_inline) = source.copy_source(&self.extras_arena);
        let Some((object, properties, extras, elements)) = self.object_arenas_mut(target) else {
            return false;
        };
        let storage = properties.duplicate(source_properties);
        let previous =
            object.copy_property_storage_from(source_inline, storage, properties, extras, elements);
        properties.release(previous);
        true
    }

    /// An array, in its array record (`ArrayObject`).
    #[inline]
    pub fn array(&self, value: Value) -> Option<&ArrayObject> {
        self.record_array(value)
    }

    /// The array a direct-array Value names; `None` for any other value, including an array
    /// in a slot.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn record_array(&self, value: Value) -> Option<&ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records, retired after weak pruning.
        Some(unsafe { self.array_records.get_live(record_id) })
    }

    /// The fixed base of the direct-array record range after its first record is allocated.
    ///
    /// Native readers combine this base with a direct-array ID from a current live, rooted
    /// `Value`. The heap must remain alive, and the reader must finish before any VM safepoint;
    /// it must resolve the record's current backing for each access because array mutation can
    /// replace that backing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn array_record_base(&self) -> Option<*const ArrayObject> {
        self.array_records.base_ptr()
    }

    /// An array's dense element backing, whether it lives in a record or a slot.
    pub fn array_elements(&self, value: Value) -> Option<&super::super::ArrayElements> {
        self.array(value)
            .and_then(|array| array.elements_if_backed(&self.extras_arena))
    }

    /// The values of the array `value`, copied out of its elements.
    pub fn array_values(&self, value: Value) -> Option<Vec<Value>> {
        let elements = self.array_elements(value)?;
        Some(elements.to_vec(&self.element_arena))
    }

    /// The dense indexed store of any object (`Object::elements`), an array record's tested
    /// first. Returns `None` for inline-element arrays (`payload` is inline values, not a pointer).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn indexed_elements(&self, value: Value) -> Option<&super::super::ArrayElements> {
        if let Some(array) = self.record_array(value) {
            return array.elements_if_backed(&self.extras_arena);
        }
        self.object(value)
            .filter(|object| !object.is_inline_array_elements())
            .map(|object| object.elements(&self.extras_arena))
    }

    /// Reads slot `index` from any object's dense indexed store, honoring inline storage and origin.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn indexed_element_at(&self, value: Value, index: usize) -> Option<Value> {
        let (extras, arena) = (&self.extras_arena, &self.element_arena);
        if let Some(array) = self.record_array(value) {
            let slot = index.checked_sub(array.origin(extras, arena))?;
            return array.element_at(slot, extras, arena);
        }
        let object = self.object(value)?;
        let is_array = object.is_array();
        let slot = index.checked_sub(usize::from(object.is_one_based_array(extras, arena)))?;
        object.element_at_where(is_array, slot, extras, arena)
    }

    /// Present (non-hole) element at `index` in any object's dense indexed store.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn indexed_present_element(&self, value: Value, index: usize) -> Option<Value> {
        self.indexed_element_at(value, index)
            .filter(|value| !value.is_deleted())
    }

    /// Dense element slot length of any object's indexed store, safe for inline arrays.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn indexed_element_len(&self, value: Value) -> Option<usize> {
        let (extras, arena) = (&self.extras_arena, &self.element_arena);
        if let Some(array) = self.record_array(value) {
            return Some(array.element_len(extras, arena));
        }
        self.object(value)
            .map(|object| object.element_len_where(object.is_array(), extras, arena))
    }

    /// The mutation edge of the direct array `value` for a change to its elements, with no
    /// barrier: for a change that stores no heap reference. `None` where `value` is no direct array.
    pub(crate) fn array_mutation(&mut self, value: Value) -> Option<Mutation<'_>> {
        value.direct_array_index()?;
        let (object, _, extras, elements) = self.object_arenas_mut(value)?;
        Some(object.mutation(extras, elements))
    }

    /// The mutation edge of the direct array `value` for a store of `stored` the write barrier
    /// passes without logging (`unlogged_array_mut`); `None` where the store would log.
    pub(crate) fn unlogged_array_mutation(&mut self, value: Value, stored: Value) -> Option<Mutation<'_>> {
        let (array, extras, arena) = self.unlogged_array_mut(value, stored)?;
        Some(array.mutation(extras, arena))
    }

    /// The array `value` for a store of `stored` the write barrier passes without logging
    /// (`unlogged_array_mutation`), with the arenas its elements change in.
    pub(in crate::heap) fn unlogged_array_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<(&mut ArrayObject, &mut ExtrasArena, &mut ElementArena)> {
        let record_id = value.direct_array_index()?;
        if self.array_records.store_logs(record_id, stored) {
            return None;
        }
        let Self {
            array_records,
            extras_arena,
            element_arena,
            ..
        } = self;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive; the store
        // logs nothing.
        let array = unsafe { array_records.get_live_mut_unbarriered(record_id) };
        Some((array, extras_arena, element_arena))
    }

    /// Takes the backing of the direct array `value`, leaving it the shared empty run; `None`
    /// where `value` is no direct array. The taken backing keeps its owner.
    pub(crate) fn take_array_elements(&mut self, value: Value) -> Option<super::super::ArrayElements> {
        Some(self.array_mutation(value)?.take_elements())
    }

    /// Replaces the backing of the direct array `value` with `fresh`, giving up the old one's
    /// owner; `false`, which changes nothing, where `value` is no direct array.
    pub(crate) fn replace_array_elements(&mut self, value: Value, fresh: super::super::ArrayElements) -> bool {
        let Some(mut edge) = self.array_mutation(value) else {
            return false;
        };
        edge.replace_elements(fresh);
        true
    }

    /// Moves the inline elements of the array `value` into an element run (`Mutation::materialize_inline`).
    pub(crate) fn materialize_inline_array_elements(&mut self, value: Value) -> Option<()> {
        self.array_mutation(value)?.materialize_inline();
        Some(())
    }

    /// Appends the Number `value` to the direct array `array` where its backing is or becomes
    /// double (`ArrayElements::push_double`); `false` changes nothing. A Number is no heap
    /// reference, so the store needs no barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn push_double_element(&mut self, array: Value, value: Value) -> bool {
        let Some(record_id) = array.direct_array_index() else {
            return false;
        };
        let (extras, arena) = (&self.extras_arena, &self.element_arena);
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive; a Number
        // writes no reference.
        let object = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
        let Some(elements) = object.elements_if_backed(extras) else {
            return false;
        };
        if !elements.is_double(arena)
            && (value.is_tagged()
                || elements.capacity(arena) != 0 && !elements.holds_only_int32(arena))
        {
            return false;
        }
        let Some(grown) = object.mutation(&mut self.extras_arena, &mut self.element_arena).push_double_element(value) else {
            return false;
        };
        self.charge_grown_elements(grown);
        true
    }

    /// Appends `value` to the direct array `array`'s elements, through the write barrier of that
    /// one store (`record_array_store_mut`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn push_array_element(&mut self, array: Value, value: Value) -> Option<()> {
        if self.push_double_element(array, value) {
            return Some(());
        }
        let grown = self.array_store_mutation(array, value)?.push_element(value);
        self.charge_grown_elements(grown);
        Some(())
    }

    /// Runs `write` on the mutation edge of the direct array `array`, charging the growth it
    /// reports; `None` where `array` is no direct array.
    pub(crate) fn grow_array_with(
        &mut self,
        array: Value,
        write: impl FnOnce(&mut Mutation<'_>) -> usize,
    ) -> Option<()> {
        let grown = write(&mut self.array_mutation(array)?);
        self.charge_grown_elements(grown);
        Some(())
    }

    /// Runs `write` on the mutation edge of `object` for storing `stored`, charging the growth
    /// it reports; `None` where `object` is not an object.
    pub(crate) fn grow_object_elements_with(
        &mut self,
        object: Value,
        stored: Value,
        write: impl FnOnce(&mut Mutation<'_>) -> usize,
    ) -> Option<()> {
        let mut edge = if self.object(object).is_some_and(|data| !data.has_extras()) {
            self.object_mutation(object)?
        } else {
            self.object_store_mutation(object, stored)?
        };
        let grown = write(&mut edge);
        self.charge_grown_elements(grown);
        Some(())
    }

    /// Charges the `grown` values an append added to a backing toward the next collection.
    pub(crate) fn charge_grown_elements(&mut self, grown: usize) {
        if grown != 0 {
            self.charge_payload_growth(grown * size_of::<Value>());
        }
    }

    /// A copy of the element backing of the direct array `source`, which takes an owner of the
    /// run (`ArrayElements::retain`): the copy shares the run until either array writes.
    pub(crate) fn retained_array_elements(&mut self, source: Value) -> Option<ArrayElements> {
        let record_id = source.direct_array_index()?;
        // SAFETY: direct-array Values name live records; the record is read, not changed.
        let record = unsafe { self.array_records.get_live(record_id) };
        let elements = record.elements(&self.extras_arena);
        Some(elements.retain(&mut self.element_arena))
    }

    /// `record_array`, mutably.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn record_array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.array_records.get_live_mut(record_id) })
    }

    /// An array, mutably, in its array record.
    pub(in crate::heap) fn array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        self.record_array_mut(value)
    }
}
