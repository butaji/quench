//! Heap access: raw getters.

use super::*;

impl Heap {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn get(&self, value: Value) -> Option<&Cell> {
        let HeapReference::LegacySlot(index) = value.heap_reference()? else {
            return None;
        };
        self.get_legacy(index)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn get_legacy(&self, index: u32) -> Option<&Cell> {
        let index = index as usize;
        if index >= self.slots.len() {
            return None;
        }
        // SAFETY: the explicit range check proves the slot index is valid.
        unsafe { self.slots.get_unchecked(index) }.cell.as_ref()
    }

    #[inline]
    pub fn get_mut(&mut self, value: Value) -> Option<&mut Cell> {
        let HeapReference::LegacySlot(index) = value.heap_reference()? else {
            return None;
        };
        let index = index as usize;
        if index >= self.slots.len()
            || self
                .slots
                .is_slab_decommitted(index / crate::heap::slots::SLOTS_PER_SLAB)
        {
            return None;
        }
        // SAFETY: the explicit range and committed-slab checks prove the slot index is accessible.
        self.remember(index);
        unsafe { self.slots.get_unchecked_mut(index).cell.as_mut() }
    }

    /// Borrow two distinct legacy cells for one mutation and one read, applying the
    /// write barrier to the mutated owner before either borrow is created.
    pub(crate) fn get_mut_and_ref(
        &mut self,
        mutable: Value,
        read_only: Value,
    ) -> Option<(&mut Cell, &Cell)> {
        let HeapReference::LegacySlot(mutable_index) = mutable.heap_reference()? else {
            return None;
        };
        let HeapReference::LegacySlot(read_only_index) = read_only.heap_reference()? else {
            return None;
        };
        let mutable_index = mutable_index as usize;
        let read_only_index = read_only_index as usize;
        if mutable_index == read_only_index
            || mutable_index >= self.slots.len()
            || read_only_index >= self.slots.len()
        {
            return None;
        }
        self.remember(mutable_index);
        let (mutable_slot, read_only_slot) =
            self.slots.get_two_mut(mutable_index, read_only_index)?;
        Some((mutable_slot.cell.as_mut()?, read_only_slot.cell.as_ref()?))
    }

    /// `get_mut` for a store of `stored` into the cell: as for a record
    /// (`get_live_mut_storing`), only a heap reference passes the write barrier, as no other
    /// value adds an edge from the cell.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get_mut_storing(&mut self, value: Value, stored: Value) -> Option<&mut Cell> {
        if stored.heap_index().is_some() {
            return self.get_mut(value);
        }
        self.get_mut_unbarriered(value)
    }

    /// `get_mut` for a write that adds no edge from the cell, past the write barrier.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn get_mut_unbarriered(&mut self, value: Value) -> Option<&mut Cell> {
        let HeapReference::LegacySlot(index) = value.heap_reference()? else {
            return None;
        };
        self.slots.get_mut(index as usize)?.cell.as_mut()
    }

    #[quench_macros::test_visible]
    pub(crate) fn is_live(&self, value: Value) -> bool {
        match value.heap_reference() {
            Some(HeapReference::LegacySlot(_)) => self.get(value).is_some(),
            Some(HeapReference::StringRecord(id)) => {
                match super::super::small_strings::small_string_local(id) {
                    Some(local) => self.small_strings.is_live(local),
                    None => self.string_records.is_live(id),
                }
            }
            reference => record_reference_test!(self, reference, is_live, false),
        }
    }
}
