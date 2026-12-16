//! The indexed store of an object: its element keys and the changes that announce them.

use super::*;
use crate::heap::{HeaderView, RunRead};

impl Object {
    /// Where an object keeps its indexed store, the one home of its index keys whatever its
    /// kind: an array without extras in its payload word, any other object in its extras,
    /// and an object without extras that is no array has none yet (the shared empty backing).
    /// `array` is `is_array()`, a constant where the caller's type knows it (`ArrayObject`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn elements_where<'a>(
        &'a self,
        array: bool,
        extras: &'a impl ExtrasRead,
    ) -> &'a super::ArrayElements {
        debug_assert!(!(array && self.is_inline_array_elements()));
        match self.extras(extras) {
            Some(record) => super::ArrayElements::from_record(&record.elements),
            // SAFETY: without extras, an array's payload word is the backing it owns.
            None if array => unsafe {
                super::ArrayElements::from_raw_ref(std::ptr::addr_of!(self.payload))
            },
            None => super::ArrayElements::empty_ref(),
        }
    }

    /// `elements_where` for a change: an object that is no array takes extras first, which
    /// then own its backing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn elements_raw_mut_where<'a>(
        &'a mut self,
        array: bool,
        extras: &'a mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> &'a mut super::ArrayElements {
        if !array {
            return super::ArrayElements::from_record_mut(
                &mut self.extras_mut(extras, arena).elements,
            );
        }
        if self.is_inline_array_elements() {
            self.materialize_inline_array_elements(arena);
        }
        match self.extras_mut_existing(extras) {
            Some(record) => super::ArrayElements::from_record_mut(&mut record.elements),
            // SAFETY: as in `elements_where`, with `&mut self` making the borrow unique.
            None => unsafe {
                super::ArrayElements::from_raw_mut(std::ptr::addr_of_mut!(self.payload))
            },
        }
    }

    /// The indexed store of any object (`elements_where`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn elements<'a>(&'a self, extras: &'a impl ExtrasRead) -> &'a super::ArrayElements {
        self.elements_where(self.is_array(), extras)
    }

    /// The indexed store for any change, its backing's included: what `announce_shrinking`
    /// retires goes first.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn elements_mut<'a>(
        &'a mut self,
        extras: &'a mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> &'a mut super::ArrayElements {
        self.announce_shrinking(extras);
        let array = self.is_array();
        self.elements_raw_mut_where(array, extras, arena)
    }

    /// What a change to an object's elements that a proof may not bound retires: the proofs
    /// that read a prototype's elements, and the running lane's array storage proofs. A change
    /// the staged `array_pop` makes in place announces itself here, as `elements_mut` does.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn announce_shrinking(&self, extras: &impl ExtrasRead) {
        // A prototype's elements answer index reads of the objects it is the prototype of.
        self.note_prototype_elements_change(extras);
        super::array_proofs::retire_array_storage_proofs();
    }

    /// Whether its indexed store holds any index key: a dense element or hole, a sparse part or
    /// an index-keyed descriptor. Its shape then lists only its other keys.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn holds_index_keys(&self, extras: &impl ExtrasRead, arena: &impl RunRead<HeaderView>) -> bool {
        self.element_len_where(self.is_array(), extras, arena) != 0
            || self.sparse(extras).is_some()
            || self.has_indexed_descriptors(extras)
    }

    /// Proxies dispatch through their traps. Of the exotic receivers only arguments
    /// objects keep their own indexed storage. Wrappers and deferred modules handle
    /// indices through their property protocols.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn owns_indexed_store(&self, extras: &ExtrasArena) -> bool {
        self.boxed_primitive(extras).is_none()
            && (!self.has_exotic_access() || self.is_arguments_object(extras))
            && self.deferred_module(extras).is_none()
    }

    /// The index keys an object's dense elements leave out, where it has any.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn sparse<'a>(
        &'a self,
        extras: &'a impl ExtrasRead,
    ) -> Option<&'a crate::heap::SparseElements> {
        self.rare(extras)?.sparse.as_deref()
    }

    /// `sparse` for a change, made present.
    pub(crate) fn sparse_mut<'a>(
        &'a mut self,
        extras: &'a mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> &'a mut crate::heap::SparseElements {
        self.rare_mut(extras, elements)
            .sparse
            .get_or_insert_with(Box::default)
    }

    /// Takes the sparse part away, leaving the object none.
    pub(crate) fn take_sparse(
        &mut self,
        extras: &mut ExtrasArena,
    ) -> Option<crate::heap::SparseElements> {
        let sparse = self.rare_existing_mut(extras)?.sparse.take()?;
        Some(*sparse)
    }

    /// `ArrayObject::replace_in_place` for any object's indexed store, where the caller knows
    /// `array` (`elements_where`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn replace_element_in_place_where(
        &mut self,
        array: bool,
        index: usize,
        value: Value,
        extras: &mut ExtrasArena,
        arena: &mut ElementArena,
    ) -> bool {
        if array && self.is_inline_array_elements() {
            if self.try_store_inline_element(index, value) {
                self.note_prototype_elements_change(extras);
                return true;
            }
            return false;
        }
        if !self
            .elements_raw_mut_where(array, extras, arena)
            .replace_in_place(arena, index, value)
        {
            return false;
        }
        self.note_prototype_elements_change(extras);
        true
    }
}
