//! The shape of an object and its layout: exact and ordinary shapes, constant marks, and the layout's stability.

use super::*;
use crate::bitset::TypedBitSet;
use std::cell::RefCell;

thread_local! {
    /// Shapes for which a stored layout may be stale. A reset of one heap cannot
    /// restore layout evidence for another heap sharing this thread.
    static LAYOUT_UNSTABLE: RefCell<TypedBitSet<ShapeId>> = const { RefCell::new(TypedBitSet::EMPTY) };
}

impl Object {
    #[inline]
    pub fn shape(&self) -> ShapeId {
        ValueVec::from_parts(0, self.aux()).shape()
    }
    /// The shape with its dictionary and exotic bits (`ValueVec::exact_auxiliary`): a cache
    /// entry, which records only shapes, matches it exactly when it matches the shape of an
    /// ordinary object outside dictionary storage.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn exact_shape(&self) -> ShapeId {
        ShapeId::from_raw(ValueVec::from_parts(0, self.aux()).exact_auxiliary())
    }
    /// An in-place layout change (prototype, integrity, storage, mark or extras).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn note_shape_layout_change(&self) {
        Self::retire_shape_layout(self.shape());
    }

    /// Both shape departures and in-place changes invalidate a stored layout.
    /// Withdraw the fact before notifying readers, including any active frames.
    pub(crate) fn retire_shape_layout(shape: ShapeId) {
        LAYOUT_UNSTABLE.with(|set| {
            set.borrow_mut().insert_growing(shape);
        });
        crate::code_dependencies::retire(crate::code_dependencies::space::SHAPE, shape.raw());
    }

    pub(crate) fn layout_unstable(shape: ShapeId) -> bool {
        LAYOUT_UNSTABLE.with(|set| set.borrow().contains(shape))
    }

    /// Whether code holds this object's values as constants (`value_vec::CONSTANT_FORM`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn holds_constant_mark(&self) -> bool {
        self.aux() & crate::value_vec::CONSTANT_FORM != 0
    }

    /// Marks this object's values as held by code (`value_vec::CONSTANT_FORM`): until the bit
    /// clears, every raw-word guard misses it and its stores go through the VM, which clears
    /// it (`note_constant_write`). The caller subscribes its reader under `exact_shape`, which
    /// the mark leaves unchanged.
    pub(crate) fn mark_constant(&mut self) {
        if !self.holds_constant_mark() {
            self.note_shape_layout_change();
        }
        self.set_aux(self.aux() | crate::value_vec::CONSTANT_FORM);
    }

    /// A write to one of this object's values, or a change of its layout or storage: where
    /// code holds its values (`holds_constant_mark`), that code retires, by the object's exact
    /// shape as it subscribed (`record_prototype_values`), and the mark clears, so later stores
    /// take every fast path again. One test of the header word otherwise.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_constant_write(&mut self) {
        if self.holds_constant_mark() {
            self.clear_constant_mark();
        }
    }

    #[inline(never)]
    pub(in crate::heap::cell) fn clear_constant_mark(&mut self) {
        crate::code_dependencies::retire_constant_write();
        prototype_values::retire(self.exact_shape());
        self.note_shape_layout_change();
        self.set_aux(self.aux() & !crate::value_vec::CONSTANT_FORM);
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn set_shape(
        &mut self,
        shape: ShapeId,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
    ) {
        self.note_constant_write();
        arena.note_shape_transition(self.shape(), shape);
        self.notify_shape_change(arena, extras);
        self.renumber_shape(shape);
    }

    /// A moving add carries its destination shape in the storage descriptor.
    /// set_properties retires the old layout and clears the constant mark.
    pub(in crate::heap) fn publish_moved_add(
        &mut self,
        next: ValueVec,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) {
        self.set_properties(next, arena, extras, elements);
        self.notify_shape_change(arena, extras);
    }

    /// Owner observers see one change whether the transition reuses storage
    /// or publishes a new storage descriptor with the destination shape.
    #[inline]
    fn notify_shape_change(&self, arena: &mut ValueArena, extras: &ExtrasArena) {
        if self.was_used_as_prototype(extras) {
            arena.note_prototype_shape_mutation();
        }
        self.note_prototype_layout_change(extras);
        self.note_global_layout_change(extras);
    }

}
