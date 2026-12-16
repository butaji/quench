//! Storage positions behind extras: the start an extras record holds, and the position a store sets.

use super::*;

impl Object {
    #[quench_macros::test_visible]
    /// The storage start of an object whose values live in the arena behind extras, as a
    /// prototype's do (its `PrototypeLookupState` lives there): the start the extras hold
    /// (`storage_position`). `None` for inline storage or no extras.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn extras_storage_start(&self, records: &impl ExtrasRead) -> Option<usize> {
        if self.meta() & OBJECT_INLINE_STORAGE != 0 {
            return None;
        }
        // SAFETY: an extras pointer names the extras this object owns.
        self.extras(records).map(|record| record.arena_start as usize)
    }

    /// `plain_storage_start` of an object outside dictionary storage, whose start bits are
    /// then an arena start rather than a dictionary id (`ValueVec::is_dictionary`): the
    /// fast case of a read that also serves dictionaries (`Heap::property_get_shaped`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn plain_shaped_start(&self) -> Option<usize> {
        if self.aux() & crate::value_vec::DICTIONARY_STORAGE != 0 {
            return None;
        }
        self.plain_storage_start()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn storage_position(&self, records: &impl ExtrasRead) -> u32 {
        match self.extras(records) {
            Some(record) => record.arena_start,
            None => self.payload_position(),
        }
    }

    /// The storage position an object without extras keeps: its payload word, or for an
    /// array, whose word holds its backing, the empty position (`set_storage_position`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn payload_position(&self) -> u32 {
        if self.meta() & OBJECT_ARRAY != 0 {
            EMPTY_POSITION
        } else {
            self.payload as u32
        }
    }

    #[inline]
    pub(in crate::heap::cell) fn set_storage_position(
        &mut self,
        records: &mut ExtrasArena,
        elements: &mut ElementArena,
        position: u32,
    ) {
        if let Some(record) = self.extras_mut_existing(records) {
            record.arena_start = position;
        } else if self.meta() & OBJECT_ARRAY != 0 && self.array_store_needs_extras(position) {
            self.extras_mut(records, elements).arena_start = position;
        } else {
            self.payload = u64::from(position);
        }
    }

    /// Whether an array's property store at `position`, under its current auxiliary word,
    /// holds anything: an array keeps its payload word for its elements, so such a store,
    /// or dictionary storage, lives behind extras.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap::cell) fn array_store_needs_extras(&self, position: u32) -> bool {
        position != EMPTY_POSITION || self.aux() & crate::value_vec::DICTIONARY_STORAGE != 0
    }

}
