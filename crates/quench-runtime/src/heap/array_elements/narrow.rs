//! Narrow backings: the 4-byte form of a backing whose values all have one.

use super::*;

impl ArrayElements {
    /// Copies a young run to an allocation of this array's own, as the collection it
    /// survives must before the nursery takes the run back; any other backing stays.
    /// Replaces a wide backing this array alone owns with a narrow copy (`NARROW_LEN`) where
    /// every value has a narrow form and the copy is smaller, as a full collection does for
    /// the arrays it keeps: the bytes it saves, or zero.
    /// Replaces a narrow backing with a wide copy of one owner, as a hot array needs for the
    /// native reads that do not decode narrow values: the same values.
    #[cold]
    #[inline]
    pub(crate) fn widen(&mut self) {
        if self.is_encoded() {
            *self = self.widened();
        }
    }

    #[inline]
    pub(crate) fn may_narrow(&self) -> bool {
        self.header().owners == 1
            && !self.is_empty()
            && self.header().capacity & (KEEP_WIDE | BIASED) == 0
            && !self.is_encoded()
    }

    pub(crate) fn narrow_in_place(&mut self) -> usize {
        if self.header().owners != 1 || self.is_encoded() || self.bias() != 0 {
            return 0;
        }
        let Some(narrow) = self.narrowed(self.allocated_bytes()) else {
            // Not every value has a narrow form, or the copy saves no block: no collection
            // tries again (a later write may change that; the array then stays wide).
            // SAFETY: a backing of one owner with a length is this array's allocation.
            unsafe { (*self.header.as_ptr()).head.capacity |= KEEP_WIDE };
            return 0;
        };
        let saved = self.allocated_bytes() - narrow.allocated_bytes();
        *self = narrow;
        saved
    }

    /// A narrow backing (`NARROW_LEN`) of `values`, when each has a narrow form and the
    /// narrow allocation is smaller than a wide one.
    /// `wide_bytes` is what the wide form takes: the narrow one must fill a smaller block of
    /// the allocator's (`GRANULE_BYTES` steps), or it saves nothing.
    pub(super) fn narrowed(&self, wide_bytes: usize) -> Option<Self> {
        let values = self.wide_values()?;
        let len = values.len();
        let layout = Self::narrow_layout(len);
        if len == 0
            || layout.size().next_multiple_of(GRANULE_BYTES)
                >= wide_bytes.next_multiple_of(GRANULE_BYTES)
        {
            return None;
        }
        let header = Self::allocate_header(layout);
        // SAFETY: the allocation is fresh and sized for a header and `len` narrow values.
        if !unsafe { write_narrow_words(header.as_ptr(), values) } {
            // SAFETY: `header` is this allocation, made with `layout`, which nothing else holds.
            unsafe { dealloc(header.as_ptr().cast(), layout) };
            return None;
        }
        // SAFETY: as above; the header precedes the narrow values it counts.
        unsafe {
            header.as_ptr().write(Header {
                head: ArrayHeaderHead {
                    owners: 1,
                    len: len as u32
                        | NARROW_LEN
                        | Origin::of_header(self.header().len).header_bits(),
                    capacity: len as u32,
                    others: self.header().others,
                },
            });
        }
        Some(Self { header })
    }

    pub(super) fn narrow_layout(capacity: usize) -> Layout {
        Layout::from_size_align(
            VALUES_OFFSET
                + capacity
                    .checked_mul(size_of::<u32>())
                    .expect("array backing overflow"),
            align_of::<Header>(),
        )
        .expect("array backing overflow")
    }
}

/// Writes the narrow form of each of `values` after `header`, in order; `false` at the first
/// value without one.
///
/// # Safety
/// `header` is a fresh allocation with room for a header and `values.len()` narrow values.
unsafe fn write_narrow_words(header: *mut Header, values: &[Value]) -> bool {
    // SAFETY: the caller's contract; the narrow values follow the header.
    let narrow = unsafe { header.cast::<u8>().add(VALUES_OFFSET).cast::<u32>() };
    for (index, value) in values.iter().enumerate() {
        let Some(word) = value.to_narrow() else {
            return false;
        };
        // SAFETY: the caller's contract; `index` is below `values.len()`.
        unsafe { narrow.add(index).write(word) };
    }
    true
}
