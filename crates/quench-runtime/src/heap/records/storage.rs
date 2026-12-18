//! Reserve the two columns used by native code together. Each unit pays
//! for a block of records and its mark bits. The mapping holds all records
//! first, then all metadata, so neither column has an interleaved stride.

use super::{RECORDS_PER_BLOCK, RecordBlock};
use crate::heap::budget::{MetadataBudget, PAGE_BYTES_FALLBACK, Reserved, TableKind};
use std::mem::{MaybeUninit, align_of, needs_drop};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;

// Used only for the allocator's size and alignment. No Unit is constructed.
#[repr(C)]
struct Unit<T> {
    records: [MaybeUninit<T>; RECORDS_PER_BLOCK],
    metadata: RecordBlock,
}

/// Own both addresses. Only the initialized metadata prefix forms a slice.
/// RecordSpace drops the live records before this reservation is released.
pub(super) struct Storage<T> {
    mapping: Option<Reserved<Unit<T>>>,
    metadata: NonNull<RecordBlock>,
    initialized: usize,
}

impl<T> Default for Storage<T> {
    fn default() -> Self {
        Self { mapping: None, metadata: NonNull::dangling(), initialized: 0 }
    }
}

impl<T> Storage<T> {
    pub(super) fn reserve(wanted: usize, floor: usize) -> Option<Self> {
        const {
            assert!(align_of::<Unit<T>>() <= PAGE_BYTES_FALLBACK);
            assert!(size_of::<[T; RECORDS_PER_BLOCK]>().is_multiple_of(align_of::<RecordBlock>()));
            assert!(!needs_drop::<RecordBlock>());
        }
        let mapping = MetadataBudget::reserve::<Unit<T>>(
            TableKind::RecordSpace,
            wanted.div_ceil(RECORDS_PER_BLOCK),
            floor.div_ceil(RECORDS_PER_BLOCK),
        )?;
        let records = mapping.base().cast::<[MaybeUninit<T>; RECORDS_PER_BLOCK]>();
        // SAFETY: each unit covers at least one record array and one block.
        // The static alignment check also covers any number of arrays.
        let metadata = unsafe { records.add(mapping.capacity()) }.cast();
        Some(Self { mapping: Some(mapping), metadata, initialized: 0 })
    }

    #[inline]
    pub(super) fn records(&self) -> Option<NonNull<MaybeUninit<T>>> {
        self.mapping.as_ref().map(|range| range.base().cast())
    }

    pub(super) fn capacity(&self) -> usize {
        self.mapping.as_ref().map_or(0, Reserved::capacity)
    }

    pub(super) fn push(&mut self, block: RecordBlock) {
        assert!(self.initialized < self.capacity());
        // SAFETY: the next reserved block is exclusively ours and outside
        // the initialized prefix. Publish it only after writing it.
        unsafe { self.metadata.as_ptr().add(self.initialized).write(block) };
        self.initialized += 1;
    }

    pub(super) fn as_ptr(&self) -> *const RecordBlock {
        self.metadata.as_ptr()
    }
}

impl<T> Deref for Storage<T> {
    type Target = [RecordBlock];

    fn deref(&self) -> &Self::Target {
        // SAFETY: push initializes exactly this prefix. The empty pointer is aligned.
        unsafe { std::slice::from_raw_parts(self.as_ptr(), self.initialized) }
    }
}

impl<T> DerefMut for Storage<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        // SAFETY: same prefix as deref, exclusively borrowed and disjoint from records.
        unsafe { std::slice::from_raw_parts_mut(self.metadata.as_ptr(), self.initialized) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_meet_without_overlap_at_the_last_record() {
        let count = 2 * RECORDS_PER_BLOCK;
        let mut storage = Storage::<[u8; 3]>::reserve(count, count).unwrap();
        assert_eq!(storage.capacity(), 2);
        assert!(storage.is_empty());
        let records = storage.records().unwrap();
        let marks = storage.as_ptr();
        assert_eq!(marks.addr() - records.addr().get(), count * 3);
        // SAFETY: count is exactly the reserved number of records.
        let last = unsafe { records.add(count - 1) };
        unsafe { last.as_ptr().write(MaybeUninit::new([1, 2, 3])) };
        storage.push(RecordBlock::new());
        storage.push(RecordBlock::new());
        storage[0].occupied[0] = u64::MAX;
        assert_eq!(storage.as_ptr(), marks);
        assert_eq!(storage[1].occupied[0], 0);
        // SAFETY: the record was initialized above and the reservation is still live.
        assert_eq!(unsafe { last.as_ref().assume_init() }, [1, 2, 3]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn reservation_faults_in_neither_column() {
        let count = RECORDS_PER_BLOCK * 128;
        let storage = Storage::<u64>::reserve(count, count).unwrap();
        let mapping = storage.mapping.as_ref().unwrap();
        let bytes = mapping.capacity() * size_of::<Unit<u64>>();
        let mut residency = vec![0; bytes.div_ceil(crate::heap::budget::page_bytes())];
        // SAFETY: the complete page-aligned mapping is live and the output
        // has one byte for each page, including any partial last page.
        let result = unsafe {
            libc::mincore(mapping.base().as_ptr().cast(), bytes, residency.as_mut_ptr())
        };
        assert_eq!(result, 0);
        assert!(residency.iter().all(|page| page & 1 == 0));
    }

    #[test]
    fn absent_and_refused_reservations_have_no_metadata() {
        let empty = Storage::<u64>::default();
        assert!(empty.records().is_none());
        assert!(empty.is_empty());
        assert!(Storage::<u64>::reserve(0, 1).is_none());
    }
}
