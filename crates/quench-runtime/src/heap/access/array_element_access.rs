//! Heap access: array element access.

use super::*;

impl Heap {
    /// `record_array_mut` for a store of `stored` into the array's elements.
    #[inline(always)]
    pub(crate) fn record_array_store_mut(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe {
            self.array_records
                .get_live_mut_storing(record_id, stored, &self.properties)
        })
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
        let Some((object, properties)) = self.object_and_arena_mut(target) else {
            return false;
        };
        let storage = properties.duplicate(source.properties());
        let previous = object.copy_property_storage_from(source, storage, properties);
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
        self.array(value).and_then(ArrayObject::elements_if_backed)
    }

    pub(crate) fn array_elements_mut(
        &mut self,
        value: Value,
    ) -> Option<&mut super::super::ArrayElements> {
        self.array_mut(value).map(ArrayObject::elements_mut)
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
        grow: impl FnOnce(&mut super::super::UniqueElements) -> R,
    ) -> Option<R> {
        let elements = self.array_mut(array)?.elements_mut().make_mut();
        let capacity = elements.capacity();
        let result = grow(elements);
        let grown = elements.capacity() - capacity;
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
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive; a Number
        // writes no reference.
        let object = unsafe { self.array_records.get_live_mut_unbarriered(record_id) };
        let Some(elements) = object.elements_if_backed() else {
            return false;
        };
        if !elements.is_double()
            && (value.is_tagged()
                || elements.capacity() != 0 && !elements.holds_only_int32())
        {
            return false;
        }
        let mut grown = 0;
        if !object.elements_mut().push_double(value, &mut grown) {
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
        let elements = self
            .record_array_store_mut(array, value)?
            .elements_mut()
            .make_mut();
        let capacity = elements.capacity();
        elements.push(value);
        let grown = elements.capacity() - capacity;
        if grown != 0 {
            self.charge_payload_growth(grown * size_of::<Value>());
        }
        Some(())
    }

    /// `record_array`, mutably.
    #[inline(always)]
    pub(crate) fn record_array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        let record_id = value.direct_array_index()?;
        // SAFETY: direct-array Values name live records; `&mut self` is exclusive.
        Some(unsafe { self.array_records.get_live_mut(record_id, &self.properties) })
    }

    /// An array, mutably, in its array record.
    pub(crate) fn array_mut(&mut self, value: Value) -> Option<&mut ArrayObject> {
        self.record_array_mut(value)
    }
}
