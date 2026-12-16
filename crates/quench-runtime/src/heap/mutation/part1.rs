//! Mutation-edge operations (slice 1): each writes one observable or metadata part of an object through `Mutation`.

use super::Mutation;
use crate::heap::{Heap, StackData};
use crate::value::Value;

impl Heap {
    /// Gives the fresh object `object` its native address: a metadata write no dependency reads yet.
    pub(crate) fn set_fresh_external_address(
        &mut self,
        object: Value,
        address: usize,
    ) -> Option<()> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, elements)| {
                object.set_external_address(extras, elements, address)
            })
    }

    /// Marks the fresh object `object` as an arguments object: a metadata write no dependency reads yet.
    pub(crate) fn set_fresh_arguments_object(&mut self, object: Value) -> Option<()> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, elements)| object.set_arguments_object(extras, elements))
    }

    /// Records that the fresh arguments object `object` maps its first `count` parameters: a metadata
    /// write no dependency reads yet.
    pub(crate) fn set_fresh_arguments_map(&mut self, object: Value, count: usize) -> Option<()> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, elements)| object.set_arguments_map(extras, elements, count))
    }
}

impl Mutation<'_> {
    /// Records the window depth of this `arguments` object. No dependency reads it: a lookup
    /// checks the activation at that depth against the object on each use.
    pub fn set_window_depth(&mut self, depth: usize) {
        self.object.set_window_depth(self.extras, depth);
    }

    /// Sets the stack slot that an error or call site's `stack` accessor reads at each access.
    pub fn set_stack_data(&mut self, data: StackData) {
        self.object.set_stack_data(self.extras, self.elements, data);
    }

    /// The table of the global values code reads from this object, made on first use; a read
    /// that folds a value from it then holds the table's cells.
    pub fn observe_global_values(&mut self) -> u32 {
        self.object.global_values_table(self.extras, self.elements)
    }

    /// Replaces a present element and returns the parameter binding the write must update.
    /// An arguments object can use either backing, including an array record.
    #[must_use]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn replace_dense_element<const ARRAY: bool>(
        &mut self,
        index: usize,
        value: Value,
    ) -> Option<usize> {
        if !self.object.replace_element_in_place_where(
            ARRAY,
            index,
            value,
            self.extras,
            self.elements,
        ) {
            self.object.announce_shrinking(self.extras);
            let elements = self
                .object
                .elements_raw_mut_where(ARRAY, self.extras, self.elements);
            elements.make_mut(self.elements).set(self.elements, index, value);
        }
        self.object.mapped_argument_slot(self.extras, index)
    }

    /// The backing slot and stored value of an element store at `index`: a one-based array
    /// stores `index - 1`, and an undefined value there stores the deleted marker. `None` when
    /// a one-based array has no slot for `index`.
    fn element_store_slot<const ARRAY: bool>(
        &mut self,
        index: usize,
        value: Value,
    ) -> Option<(usize, Value)> {
        let extras = &mut *self.extras;
        let elements = &mut *self.elements;
        let data = &mut *self.object;
        if ARRAY && data.is_one_based_array(extras, elements) {
            let slot = index.checked_sub(1)?;
            let stored = if value.is_undefined() {
                Value::DELETED
            } else {
                value
            };
            Some((slot, stored))
        } else {
            Some((index, value))
        }
    }

    /// Overwrites the present, non-deleted dense element `index` when the object's element
    /// facts allow an in-place store; `false` leaves the store to the general path.
    pub fn replace_present_element<const ARRAY: bool>(
        &mut self,
        index: usize,
        value: Value,
    ) -> bool {
        let Some((slot, stored)) = self.element_store_slot::<ARRAY>(index, value) else {
            return false;
        };
        let extras = &mut *self.extras;
        let elements = &mut *self.elements;
        let data = &mut *self.object;
        if data.has_indexed_descriptors(extras)
            || data.is_frozen(extras)
            || data.arguments_map(extras).is_some()
        {
            return false;
        }
        if !data
            .element_at_where(ARRAY, slot, extras, elements)
            .is_some_and(|present| !present.is_deleted())
        {
            return false;
        }
        // A backing the object owns alone is written in place, which changes no backing (so no
        // array storage proof retires); a shared one is copied first.
        if !data.replace_element_in_place_where(ARRAY, slot, stored, extras, elements) {
            data.announce_shrinking(extras);
            let backing = data.elements_raw_mut_where(ARRAY, extras, elements);
            backing.make_mut(elements).set(elements, slot, stored);
        }
        true
    }
}
