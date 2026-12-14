//! Mutation-edge operations (slice 3): each writes one observable or metadata part of an object through `Mutation`.

use super::Mutation;
use crate::heap::{ArrayElements, ElementArena, Heap, StructuredSerialization};
use crate::value::Value;

impl Heap {
    /// Marks the object `object` as not transferable by structured clone, a host marker no compiled code reads.
    pub(crate) fn forbid_structured_transfer(&mut self, object: Value) -> Option<()> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, elements)| object.forbid_structured_transfer(extras, elements))
    }

    /// Sets the structured-serialization policy of `object`, a host marker that no compiled code reads.
    pub(crate) fn set_structured_serialization(
        &mut self,
        object: Value,
        policy: StructuredSerialization,
    ) -> Option<()> {
        self.widened_object_arenas(object)
            .map(|(object, _, extras, elements)| {
                object.set_structured_serialization(extras, elements, policy)
            })
    }
}

impl Mutation<'_> {
    /// Notes a write to the global binding at `index` of this global object.
    pub(crate) fn note_global_binding_write(&mut self, index: u32) {
        self.object
            .note_global_binding_write(self.extras, self.elements, index);
    }

    /// Readies this object's prototype lookup state when it is used as a prototype.
    pub(crate) fn prepare_prototype_lookup(&mut self) {
        self.object.prepare_prototype_lookup(self.extras, self.elements);
    }

    /// Deletes the present dense element at `slot`, in place when the elements allow it.
    pub(crate) fn delete_dense_element(&mut self, slot: usize) {
        let is_array = self.object.is_array();
        if !self.object.replace_element_in_place_where(
            is_array,
            slot,
            Value::DELETED,
            self.extras,
            self.elements,
        ) {
            let elements = self.object.elements_mut(self.extras, self.elements);
            elements
                .make_mut(self.elements)
                .set(self.elements, slot, Value::DELETED);
        }
    }

    /// The elements for an in-place store by a loop region: `None` unless they are ordinary, no
    /// prototype's dependents read them and their backing is owned alone.
    pub(crate) fn ordinary_elements_for_store(
        &mut self,
    ) -> Option<(&mut ArrayElements, &mut ElementArena)> {
        if !self.object.holds_ordinary_elements(self.extras)
            || self.object.was_used_as_prototype(self.extras)
        {
            return None;
        }
        let arena = &mut *self.elements;
        let elements = self.object.elements_mut(self.extras, arena);
        (elements.owner_count(arena) == 1).then_some((elements, arena))
    }
}
