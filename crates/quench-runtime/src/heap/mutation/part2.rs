//! Mutation-edge operations (slice 2): each writes one observable or metadata part of an object through `Mutation`.

use super::Mutation;
use crate::ModuleSource;
use crate::bytecode::Atom;
use crate::heap::{ArrayElements, Heap, NormalizedKey};
use crate::value::Value;
use crate::vm::program_store::ProgramId;

impl Mutation<'_> {

    /// Brands the object a module namespace, which makes it exotic.
    pub fn set_module_namespace(&mut self) {
        self.object.set_module_namespace(self.extras, self.elements);
    }

    /// Replaces the bindings a module namespace reads its exports from.
    pub fn set_module_bindings(&mut self, bindings: Vec<(Atom, ProgramId, u16)>) {
        self.object.set_module_bindings(self.extras, self.elements, bindings);
    }

    /// Sets or clears the module a deferred namespace evaluates.
    pub fn set_deferred_module(&mut self, module: Option<ModuleSource>) {
        self.object.set_deferred_module(self.extras, self.elements, module);
    }

    /// Stores `value` under the raw-table key `key`, or removes the key when `value` is undefined.
    pub fn set_value_key(&mut self, norm: NormalizedKey, key: Value, value: Value) {
        self.object.value_key_set(self.extras, self.elements, norm, key, value);
    }

    /// Records which descriptor kinds the object now holds: side, indexed and length.
    pub fn mark_descriptors(&mut self, index: bool, length: bool) {
        self.object.mark_side_descriptors(self.extras, self.elements);
        if index {
            self.object.mark_indexed_descriptors(self.extras, self.elements);
        }
        if length {
            self.object.mark_length_descriptor(self.extras, self.elements);
        }
    }

    /// The object's elements for a store, with the element arena they live in.
    #[inline(always)]
    pub fn elements_and_arena(&mut self) -> (&mut ArrayElements, &mut crate::heap::ElementArena) {
        let elements = self.object.elements_mut(self.extras, self.elements);
        (elements, &mut *self.elements)
    }
}

impl Heap {
    /// Sets the boxed primitive of a fresh object, a metadata write no code reads yet.
    pub(crate) fn set_fresh_boxed_primitive(&mut self, object: Value, value: Value) -> Option<()> {
        self.widened_object_and_arena(object)
            .map(|(object, _, extras, elements)| object.set_boxed_primitive(extras, elements, value))
    }

    /// Marks a fresh object as raw JSON, a metadata write no code reads yet.
    pub(crate) fn set_fresh_raw_json(&mut self, object: Value) -> Option<()> {
        self.widened_object_and_arena(object)
            .map(|(object, _, extras, elements)| object.set_raw_json(extras, elements))
    }

    /// Brands a fresh object a module namespace, a metadata write no code reads yet.
    pub(crate) fn set_fresh_module_namespace(&mut self, object: Value) -> Option<()> {
        self.widened_object_and_arena(object)
            .map(|(object, _, extras, elements)| object.set_module_namespace(extras, elements))
    }

    /// Sets the export bindings of a fresh namespace, a metadata write no code reads yet.
    pub(crate) fn set_fresh_module_bindings(
        &mut self,
        object: Value,
        bindings: Vec<(Atom, ProgramId, u16)>,
    ) -> Option<()> {
        self.widened_object_and_arena(object)
            .map(|(object, _, extras, elements)| object.set_module_bindings(extras, elements, bindings))
    }

    /// Sets the deferred module of a fresh namespace, a metadata write no code reads yet.
    pub(crate) fn set_fresh_deferred_module(
        &mut self,
        object: Value,
        module: ModuleSource,
    ) -> Option<()> {
        self.widened_object_and_arena(object)
            .map(|(object, _, extras, elements)| object.set_deferred_module(extras, elements, Some(module)))
    }
}
