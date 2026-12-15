//! Heap access: array element access.

use crate::heap::ArrayElements;
use super::*;
use crate::heap::ElementArena;

impl Heap {
    /// The arena every array's element run lives in: the reads of `ArrayElements` take it.
    #[inline(always)]
    pub fn element_arena(&self) -> &ElementArena {
        &self.element_arena
    }

    /// The element arena for a write: `ArrayElements::set` and `remove` take it mutably.
    #[inline(always)]
    pub(crate) fn element_arena_mut(&mut self) -> &mut ElementArena {
        &mut self.element_arena
    }

    /// `record_array_mut` for a store of `stored` into the array's elements.
    #[inline(always)]
    pub(crate) fn record_array_store_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.array_records.get_live_mut_storing(record_id, stored) })
    }

    /// `record_array_store_mut` for a store the write barrier passes without logging, else
    /// `None`: the caller takes the logging store elsewhere, so its own path makes no call.
    #[inline(always)]
    pub fn record_array_store_mut_unlogged(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        if self.array_records.store_logs(record_id, stored) {
            return None;
        }
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive; the store
        // logs nothing.
        Some(unsafe { self.array_records.get_live_mut_unbarriered(record_id) })
    }

    /// `ArrayObject::replace_in_place` of the direct array `value` at `index`, for a value the
    /// write barrier passes unlogged (`record_array_store_mut_unlogged`); `false` otherwise.
    #[inline(always)]
    pub(crate) fn replace_record_element_unlogged(
        &mut self,
        value: Value,
        index: usize,
        stored: Value,
    ) -> bool {
        let Some(record_id) = value.direct_array_index() else {
            return false;
        };
        if self.array_records.store_logs(record_id, stored) {
            return false;
        }
        let (extras, arena) = (&mut self.extras_arena, &mut self.element_arena);
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive; the store
        // logs nothing.
        let array = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
        array.replace_in_place(index, stored, extras, arena)
    }

    /// `array_mut` for a store of `stored` into the array's elements.
    #[inline(always)]
    pub(crate) fn array_store_mut(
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
    #[inline(always)]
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
    #[inline(always)]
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
    #[inline(always)]
    pub fn indexed_elements(&self, value: Value) -> Option<&super::super::ArrayElements> {
        if let Some(array) = self.record_array(value) {
            return array.elements_if_backed(&self.extras_arena);
        }
        self.object(value)
            .filter(|object| !object.is_inline_array_elements())
            .map(|object| object.elements(&self.extras_arena))
    }

    /// Reads slot `index` from any object's dense indexed store, honoring inline storage and origin.
    #[inline(always)]
    pub(crate) fn indexed_element_at(&self, value: Value, index: usize) -> Option<Value> {
        let (extras, arena) = (&self.extras_arena, &self.element_arena);
        if let Some(array) = self.record_array(value) {
            let slot = index.checked_sub(array.origin(extras, arena))?;
            return array.element_at(slot, extras, arena);
        }
        let object = self.object(value)?;
        let is_array = object.is_array();
        let slot =
            index.checked_sub(usize::from(is_array && object.is_one_based_array(extras, arena)))?;
        object.element_at_where(is_array, slot, extras, arena)
    }

    /// Present (non-hole) element at `index` in any object's dense indexed store.
    #[inline(always)]
    pub(crate) fn indexed_present_element(&self, value: Value, index: usize) -> Option<Value> {
        self.indexed_element_at(value, index)
            .filter(|value| !value.is_deleted())
    }

    /// Dense element slot length of any object's indexed store, safe for inline arrays.
    #[inline(always)]
    pub(crate) fn indexed_element_len(&self, value: Value) -> Option<usize> {
        let (extras, arena) = (&self.extras_arena, &self.element_arena);
        if let Some(array) = self.record_array(value) {
            return Some(array.element_len(extras, arena));
        }
        self.object(value)
            .map(|object| object.element_len_where(object.is_array(), extras, arena))
    }

    /// The element backing of the direct array `value`, for a change, with the element arena it
    /// lives in (`ArrayObject::elements_mut`).
    pub(crate) fn array_elements_and_arena(
        &mut self,
        value: Value,
    ) -> Option<(&mut super::super::ArrayElements, &mut ElementArena)> {
        let record_id = value.direct_array_index()?;
        let extras = &mut self.extras_arena;
        let arena = &mut self.element_arena;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        let array = unsafe { self.array_records.get_live_mut(record_id) };
        let elements = array.elements_mut(extras, arena);
        Some((elements, arena))
    }

    /// Takes the backing of the direct array `value`, leaving it the shared empty run; `None`
    /// where `value` is no direct array. The taken backing keeps its owner.
    pub(crate) fn take_array_elements(&mut self, value: Value) -> Option<super::super::ArrayElements> {
        let (elements, _) = self.array_elements_and_arena(value)?;
        Some(std::mem::replace(elements, super::super::ArrayElements::new()))
    }

    /// Replaces the backing of the direct array `value` with `fresh`, giving up the old one's
    /// owner; `false`, which changes nothing, where `value` is no direct array.
    pub(crate) fn replace_array_elements(&mut self, value: Value, fresh: super::super::ArrayElements) -> bool {
        let Some((elements, arena)) = self.array_elements_and_arena(value) else {
            return false;
        };
        std::mem::replace(elements, fresh).release(arena);
        true
    }

    /// The array `value` for a store of `stored` the write barrier passes without logging
    /// (`record_array_store_mut_unlogged`), with the arenas its elements change in.
    pub(crate) fn unlogged_array_mut(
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

    /// Stores the int32 `value` at element `index` of the array `array` through the unlogged
    /// barrier (`unlogged_array_mut`): in place where the backing is the array's alone, else
    /// through the elements for the change. `None` when the store is logged or `array` is no
    /// direct array.
    pub(crate) fn unlogged_array_store_element(
        &mut self,
        array: Value,
        index: usize,
        value: Value,
    ) -> Option<()> {
        let (record, extras, arena) = self.unlogged_array_mut(array, value)?;
        if !record.replace_in_place(index, value, extras, arena) {
            record.elements_mut(extras, arena).make_mut(arena).set(arena, index, value);
        }
        Some(())
    }

    /// Moves the inline elements of the array `value` into an element run (`materialize_inline_elements`).
    pub(crate) fn materialize_inline_array_elements(&mut self, value: Value) -> Option<()> {
        let record_id = value.direct_array_index()?;
        let Self {
            array_records,
            element_arena,
            ..
        } = self;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        let array = unsafe { array_records.get_live_mut(record_id) };
        array.materialize_inline_elements(element_arena);
        Some(())
    }


    /// Grows the elements `array` owns through `grow`, charging what their capacity grew
    /// toward the next collection (`charge_payload_growth`) at the weight `alloc` gives a
    /// cell's own payload. A live array's element storage grows only through here, so a loop
    /// that only stores into arrays still makes collections due (TOD-125). Inlined into each
    /// append: out of line it cost each `push` 30 more instructions (V8-v7 DeltaBlue,
    /// Callgrind, once retiring array storage proofs grew `ArrayObject::elements_mut`).
    #[inline(always)]
    pub(crate) fn grow_array_elements<R>(
        &mut self,
        array: Value,
        grow: impl FnOnce(&mut super::super::UniqueElements, &mut ElementArena) -> R,
    ) -> Option<R> {
        self.grow_elements_where(|heap| heap.array_elements_and_arena(array), grow)
    }

    /// `grow_array_elements` of any object's indexed store (`Object::elements_mut`).
    pub(crate) fn grow_elements<R>(
        &mut self,
        object: Value,
        grow: impl FnOnce(&mut super::super::UniqueElements, &mut ElementArena) -> R,
    ) -> Option<R> {
        self.grow_elements_where(
            |heap| {
                heap.object_mutation(object)
                    .map(|mutation| mutation.into_elements())
            },
            grow,
        )
    }

    /// The growth `grow_array_elements` charges, of the elements `elements` finds.
    #[inline(always)]
    fn grow_elements_where<R>(
        &mut self,
        elements: impl FnOnce(&mut Self) -> Option<(&mut super::super::ArrayElements, &mut ElementArena)>,
        grow: impl FnOnce(&mut super::super::UniqueElements, &mut ElementArena) -> R,
    ) -> Option<R> {
        let (backing, arena) = elements(self)?;
        let unique = backing.make_mut(arena);
        let capacity = unique.capacity(arena);
        let result = grow(unique, arena);
        let grown = unique.capacity(arena) - capacity;
        self.charge_payload_growth(grown * size_of::<Value>());
        Some(result)
    }

    /// Appends the Number `value` to the direct array `array` where its backing is or becomes
    /// double (`ArrayElements::push_double`); `false` changes nothing. A Number is no heap
    /// reference, so the store needs no barrier.
    #[inline(always)]
    pub(crate) fn push_double_element(&mut self, array: Value, value: Value) -> bool {
        let Some(record_id) = array.direct_array_index() else {
            return false;
        };
        let extras = &mut self.extras_arena;
        let arena = &mut self.element_arena;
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
        let mut grown = 0;
        if !object
            .elements_mut(extras, arena)
            .push_double(arena, value, &mut grown)
        {
            return false;
        }
        if grown != 0 {
            self.charge_payload_growth(grown * size_of::<Value>());
        }
        true
    }

    /// Appends `value` to the direct array `array`'s elements, as `grow_array_elements` grows
    /// them, through the write barrier of that one store (`record_array_store_mut`).
    #[inline(always)]
    pub(crate) fn push_array_element(&mut self, array: Value, value: Value) -> Option<()> {
        if self.push_double_element(array, value) {
            return Some(());
        }
        let record_id = array.direct_array_index()?;
        let extras = &mut self.extras_arena;
        let arena = &mut self.element_arena;
        // SAFETY: as in `record_array_store_mut`: a direct-array Value names a live record.
        let record = unsafe { self.array_records.get_live_mut_storing(record_id, value) };
        let elements = record.elements_mut(extras, arena).make_mut(arena);
        let capacity = elements.capacity(arena);
        elements.push(arena, value);
        let grown = elements.capacity(arena) - capacity;
        if grown != 0 {
            self.charge_payload_growth(grown * size_of::<Value>());
        }
        Some(())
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
    #[inline(always)]
    pub(crate) fn record_array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.array_records.get_live_mut(record_id) })
    }

    /// An array, mutably, in its array record.
    pub(crate) fn array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        self.record_array_mut(value)
    }
}
