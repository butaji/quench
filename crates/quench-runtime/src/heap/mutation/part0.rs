//! Mutation-edge operations (slice 0): each writes one observable or metadata part of an object through `Mutation`.

use super::Mutation;
use crate::heap::ElementArena;
use crate::heap::array_proofs::retire_array_storage_proofs;
use crate::heap::{ArrayElements, Heap, INLINE_PROPERTY_COUNT, SparseElements};
use crate::value::Value;
use crate::value_vec::ValueVec;
use quench_edge::{Proven, SlotClass};

impl<'o> Mutation<'o> {
    /// Stores `value` at value `slot` inline when the payload word takes it (`Ok`). Otherwise
    /// returns the object's property storage for the caller's arena store, or its inline form
    /// when the inline values must move to the arena first.
    pub(crate) fn store_value_slot(
        &mut self,
        slot: usize,
        class: &Proven<SlotClass>,
        value: Value,
    ) -> Result<(), ValueVec> {
        self.object.note_value_write(self.extras, slot);
        let vector = self.object.properties(self.extras);
        if vector.has_inline_property_storage()
            && self
                .object
                .store_inline_narrow(self.extras, self.elements, slot, class, value)
        {
            Ok(())
        } else {
            Err(vector)
        }
    }

    /// Notes a write to the object's values, then stores `values` as its payload word when they
    /// pack there (`Object::store_packed_inline_values`); `false` stores nothing.
    pub(crate) fn store_packed_inline_values(
        &mut self,
        values: [Value; INLINE_PROPERTY_COUNT],
    ) -> bool {
        self.object.note_constant_write();
        self.object.store_packed_inline_values(self.extras, values)
    }

    /// Stores `value` at inline `slot`, notifying the readers of the object's values.
    #[cfg(test)]
    pub(crate) fn set_inline_property(&mut self, slot: usize, value: Value) {
        self.object.note_value_write(self.extras, slot);
        self.object
            .set_inline_property(self.extras, self.elements, slot, value);
    }

    /// The object's sparse part for a change, made present and marked (`Object::sparse_mut`).
    pub(crate) fn sparse_elements(&mut self) -> &mut SparseElements {
        self.object.note_prototype_elements_change(self.extras);
        self.object.mark_sparse_elements(self.extras, self.elements);
        self.object.sparse_mut(self.extras, self.elements)
    }

    /// Takes the object's sparse part away, leaving it none (`Object::take_sparse`).
    pub(crate) fn take_sparse(&mut self) -> Option<SparseElements> {
        self.object.note_prototype_elements_change(self.extras);
        self.object.take_sparse(self.extras)
    }

    /// The object's indexed store for a change, which announces it first (`Object::elements_mut`),
    /// with the element arena it lives in.
    pub(crate) fn into_elements(self) -> (&'o mut ArrayElements, &'o mut ElementArena) {
        let Self {
            object,
            extras,
            elements,
        } = self;
        let backing = object.elements_mut(extras, elements);
        (backing, elements)
    }

    /// Marks the object's values as held by code (`Object::mark_constant`). The caller subscribes
    /// its reader under the object's exact shape, which the mark leaves unchanged.
    pub(crate) fn mark_constant(&mut self) {
        self.object.mark_constant();
    }

    /// Marks the object as a prototype (`Object::mark_as_prototype`), which retires what reads its
    /// layout and elements.
    pub(crate) fn mark_as_prototype(&mut self) {
        self.object.mark_as_prototype(self.extras, self.elements);
    }

    /// Unmaps the argument `index` from its parameter, retiring the array storage proofs as
    /// `Object::set_arguments_map` does.
    pub(crate) fn unmap_argument(&mut self, index: usize) {
        if let Some(mapping) = self.object.arguments_map_mut(self.extras) {
            retire_array_storage_proofs();
            mapping.remove(index);
        }
    }
}

impl Heap {
    /// The property storage of `object` in its wide form, widening a narrow run as `object_mut`
    /// does: a storage form change that no dependency reads.
    pub(crate) fn widened_property_storage(&mut self, object: Value) -> Option<ValueVec> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, _)| object.properties(extras))
    }
}
