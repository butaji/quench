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
use crate::value::Value;

/// One of an object's integrity bits, set or cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Integrity {
    /// `[[Extensible]]`: `false` takes no new property.
    Extensible(bool),
    /// The frozen bit: set by `Object.freeze` after the object is made non-extensible.
    Frozen(bool),
}

/// A pending write of one object, which notifies its dependencies when applied.
pub struct Mutation<'o> {
    object: &'o mut Object,
}

impl super::Heap {
    /// The write edge of the object `value`, or `None` when it is not an object.
    #[inline(always)]
    pub(crate) fn object_mutation(&mut self, value: Value) -> Option<Mutation<'_>> {
        self.object_mut(value).map(Object::mutation)
    }

    /// The write edge of the object `value` for a store of `stored`: the write barrier applies when `stored` is a
    /// heap reference.
    #[inline(always)]
    pub(crate) fn object_store_mutation(&mut self, value: Value, stored: Value) -> Option<Mutation<'_>> {
        self.object_store_mut(value, stored).map(Object::mutation)
    }
}

impl Object {
    /// The notifying write edge for this object.
    pub fn mutation(&mut self) -> Mutation<'_> {
        Mutation { object: self }
    }
}

impl Mutation<'_> {
    /// Makes `proto` the object's prototype (`[[SetPrototypeOf]]` after its checks).
    pub fn set_prototype(&mut self, proto: Value) {
        self.object.note_constant_write();
        self.object.note_prototype_layout_change();
        self.object.note_shape_layout_change();
        self.object.set_proto(proto);
    }

    /// Sets an integrity bit. A prototype's readers and the global code that holds this object's
    /// layout retire before the bit changes.
    pub fn set_integrity(&mut self, integrity: Integrity) {
        self.object.note_prototype_layout_change();
        self.object.note_global_layout_change();
        self.object.note_shape_layout_change();
        retire_array_storage_proofs();
        self.object.set_integrity(integrity);
    }
}
