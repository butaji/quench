//! The shape of an object and its layout: exact and ordinary shapes, constant marks, and the layout's stability.

use super::*;

thread_local! {
    /// Shapes for which a stored layout may be stale. A reset of one heap cannot
    /// restore layout evidence for another heap sharing this thread.
    static LAYOUT_UNSTABLE: std::cell::RefCell<BitSet> = std::cell::RefCell::default();
}

impl Object {
    #[inline]
    pub fn shape(&self) -> ShapeId {
        ValueVec::from_parts(0, self.aux()).shape()
    }
    /// The shape with its dictionary and exotic bits (`ValueVec::exact_auxiliary`): a cache
    /// entry, which records only shapes, matches it exactly when it matches the shape of an
    /// ordinary object outside dictionary storage.
    #[inline(always)]
    pub fn exact_shape(&self) -> ShapeId {
        ShapeId::from_raw(ValueVec::from_parts(0, self.aux()).exact_auxiliary())
    }
    /// The shape with its exotic bit and without its dictionary bit: a recorded shape
    /// matches it exactly when it matches the shape of an ordinary object, in whatever
    /// storage (`ValueVec::EXOTIC_ACCESS`).
    #[inline(always)]
    pub(crate) fn ordinary_shape(&self) -> ShapeId {
        ShapeId::from_raw(
            self.aux()
                & !(crate::value_vec::DICTIONARY_STORAGE
                    | crate::value_vec::STORAGE_FORM
                    | crate::value_vec::CONSTANT_FORM),
        )
    }

    /// An in-place layout change (prototype, integrity, storage, mark or extras).
    #[inline(always)]
    pub(in crate::heap) fn note_shape_layout_change(&self) {
        Self::retire_shape_layout(self.shape());
    }

    /// Both shape departures and in-place changes invalidate a stored layout.
    /// Withdraw the fact before notifying readers, including any active frames.
    pub(crate) fn retire_shape_layout(shape: ShapeId) {
        LAYOUT_UNSTABLE.with(|set| {
            set.borrow_mut().insert_growing(shape.index());
        });
        crate::code_dependencies::retire(crate::code_dependencies::space::SHAPE, shape.raw());
    }

    pub(crate) fn layout_unstable(shape: ShapeId) -> bool {
        LAYOUT_UNSTABLE.with(|set| set.borrow().contains(shape.index()))
    }

    /// Whether code holds this object's values as constants (`value_vec::CONSTANT_FORM`).
    #[inline(always)]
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
    /// shape as it subscribed (`watch_prototype_values`), and the mark clears, so later stores
    /// take every fast path again. One test of the header word otherwise.
    #[inline(always)]
    pub(crate) fn note_constant_write(&mut self) {
        if self.holds_constant_mark() {
            self.clear_constant_mark();
        }
    }

    #[inline(never)]
    pub(in crate::heap::cell) fn clear_constant_mark(&mut self) {
        prototype_values::retire(self.exact_shape().raw());
        self.note_shape_layout_change();
        self.set_aux(self.aux() & !crate::value_vec::CONSTANT_FORM);
    }
    #[inline(always)]
    pub(crate) fn set_shape(
        &mut self,
        shape: ShapeId,
        arena: &mut ValueArena,
        extras: &mut ExtrasArena,
    ) {
        self.note_constant_write();
        arena.note_shape_transition(self.shape(), shape);
        if self.was_used_as_prototype(extras) {
            arena.note_prototype_shape_mutation();
        }
        self.note_prototype_layout_change(extras);
        self.note_global_layout_change(extras);
        self.renumber_shape(shape);
    }

}
