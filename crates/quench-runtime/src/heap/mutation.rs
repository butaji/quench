//! The typed write edge for an object's prototype link and integrity.
//!
//! Dependent code (watches, code readers, cached proofs) relies on an object's prototype link and
//! integrity bits. A write of either goes through `Mutation`, which notifies those dependencies in
//! the same step. The raw setters on `Object` are private to the heap, so a write that skips the
//! notification does not compile outside this module.

mod part0;
mod part1;
mod part2;
mod part3;

use super::array_proofs::retire_array_storage_proofs;
use super::cell::Object;
use super::element_arena::ElementArena;
use super::extras_arena::ExtrasArena;
use crate::value::Value;
use crate::value_vec::ValueArena;

/// One of an object's integrity bits, set or cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    /// `[[Extensible]]`: `false` takes no new property.
    Extensible(bool),
    /// The frozen bit: set by `Object.freeze` after the object is made non-extensible.
    Frozen(bool),
}

/// A pending write of one object, its extras and its elements' arena, which notifies its
/// dependencies when applied.
pub struct Mutation<'o> {
    object: &'o mut Object,
    extras: &'o mut ExtrasArena,
    elements: &'o mut ElementArena,
}

impl super::Heap {
    /// The write edge of the object `value`, or `None` when it is not an object. The object is
    /// widened first (`object_mut`), then borrowed with the extras arena (`object_and_arena_mut`).
    #[inline(always)]
    pub(crate) fn object_mutation(&mut self, value: Value) -> Option<Mutation<'_>> {
        let (object, _, extras, elements) = self.widened_object_arenas(value)?;
        Some(Mutation {
            object,
            extras,
            elements,
        })
    }

    /// The write edge of the object `value` for a store of `stored`: the write barrier applies when `stored` is a
    /// heap reference. The store keeps a narrow run in place, so the object is not widened.
    #[inline(always)]
    pub(crate) fn object_store_mutation(
        &mut self,
        value: Value,
        stored: Value,
    ) -> Option<Mutation<'_>> {
        self.object_store_mut(value, stored)?;
        let (object, _, extras, elements) = self.object_arenas_mut(value)?;
        Some(Mutation {
            object,
            extras,
            elements,
        })
    }

    /// The write edge of the array `object` for a store of `stored` (`array_store_mut`): the
    /// array's object, with the extras arena.
    #[inline(always)]
    pub(crate) fn array_store_mutation(
        &mut self,
        object: Value,
        stored: Value,
    ) -> Option<Mutation<'_>> {
        self.array_store_mut(object, stored)?;
        let (object, _, extras, elements) = self.object_arenas_mut(object)?;
        Some(Mutation {
            object,
            extras,
            elements,
        })
    }

    /// The object `value`, widened as `object_mut` widens it, with the property and extras arenas
    /// borrowed apart (`object_and_arena_mut`).
    pub(crate) fn widened_object_and_arena(
        &mut self,
        value: Value,
    ) -> Option<(&mut Object, &mut ValueArena, &mut ExtrasArena)> {
        self.object_mut(value)?;
        self.object_and_arena_mut(value)
    }

    /// `widened_object_and_arena` with the element arena too, for a change that may take extras.
    pub(crate) fn widened_object_arenas(
        &mut self,
        value: Value,
    ) -> Option<(
        &mut Object,
        &mut ValueArena,
        &mut ExtrasArena,
        &mut ElementArena,
    )> {
        self.object_mut(value)?;
        self.object_arenas_mut(value)
    }
}

impl Object {
    /// The notifying write edge for this object, with the arenas it reads and writes.
    pub(crate) fn mutation<'o>(
        &'o mut self,
        extras: &'o mut ExtrasArena,
        elements: &'o mut ElementArena,
    ) -> Mutation<'o> {
        Mutation {
            object: self,
            extras,
            elements,
        }
    }
}

impl Mutation<'_> {
    /// Makes `proto` the object's prototype (`[[SetPrototypeOf]]` after its checks).
    pub fn set_prototype(&mut self, proto: Value) {
        self.object.note_constant_write();
        self.object.note_prototype_layout_change(self.extras);
        self.object.note_shape_layout_change();
        self.object.set_proto(proto);
    }

    /// Sets an integrity bit. A prototype's readers and the global code that holds this object's
    /// layout retire before the bit changes.
    pub fn set_integrity(&mut self, integrity: Integrity) {
        self.object.note_prototype_layout_change(self.extras);
        self.object.note_global_layout_change(self.extras);
        self.object.note_shape_layout_change();
        retire_array_storage_proofs();
        self.object.set_integrity(integrity);
    }
}
