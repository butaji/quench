//! Narrow backings: the 4-byte form of a backing whose values all have one.

use super::*;
use quench_alloc::GRANULE_BYTES;

impl ArrayElements {
    /// Replaces an encoded backing with a wide copy of one owner, as a hot array needs for the
    /// native reads that do not decode narrow values: the same values.
    #[cold]
    #[inline]
    pub(crate) fn widen(&mut self, arena: &mut ElementArena) {
        if self.is_encoded(arena) {
            self.detach(arena);
        }
    }

    #[inline]
    pub(crate) fn may_narrow(&self, arena: &impl RunRead<HeaderView>) -> bool {
        self.owner_count(arena) == 1
            && !self.is_empty(arena)
            && arena.header(self.run).capacity_word() & (KEEP_WIDE | BIASED) == 0
            && !self.is_encoded(arena)
    }

    /// Replaces a wide backing this array alone owns with a narrow copy (`NARROW_LEN`) where
    /// every value has a narrow form and the copy is smaller, as a full collection does for the
    /// arrays it keeps: the bytes it saves, or zero. Where no narrow copy exists, the backing is
    /// marked `KEEP_WIDE`, so no collection tries again.
    pub(crate) fn narrow_in_place(&mut self, arena: &mut ElementArena) -> usize {
        if self.owner_count(arena) != 1 || self.is_encoded(arena) || self.front(arena) != 0 {
            return 0;
        }
        let wide_bytes = self.allocated_bytes(arena);
        let Some(narrow) = self.narrowed(arena, wide_bytes) else {
            arena.header_mut(self.run).capacity |= KEEP_WIDE;
            return 0;
        };
        let saved = wide_bytes - narrow.allocated_bytes(arena);
        self.replace_run(arena, narrow);
        saved
    }

    /// A narrow run (`NARROW_LEN`) of this backing's values, of one owner, when each has a narrow
    /// form and the narrow allocation is smaller than the `wide_bytes` of the wide one. The narrow
    /// one must fill a smaller block of the allocator's (`GRANULE_BYTES` steps), or it saves nothing.
    pub(super) fn narrowed(&self, arena: &mut ElementArena, wide_bytes: usize) -> Option<Self> {
        if self.is_encoded(arena) {
            return None;
        }
        let view = self.view(arena);
        let len = view.len();
        let kind = ElementKind {
            encoding: Encoding::Narrow,
            origin: view.origin(),
        };
        let narrow_bytes = ElementArena::bytes_for(kind, len);
        if len == 0
            || narrow_bytes.next_multiple_of(GRANULE_BYTES)
                >= wide_bytes.next_multiple_of(GRANULE_BYTES)
        {
            return None;
        }
        let fresh = arena.alloc(kind, len as u32);
        let target = Self { run: fresh }.narrow_ptr_mut(arena);
        // SAFETY: this backing's wide values are `len` initialized `Value`s, and `fresh` holds `len`
        // narrow slots from its first value.
        if !unsafe { write_narrow(self.wide_ptr(arena), target, len) } {
            arena.release(fresh);
            return None;
        }
        let header = arena.header_mut(fresh);
        header.len = len as u32 | NARROW_LEN | view.origin().header_bits();
        header.others = view.others();
        Some(Self { run: fresh })
    }
}

/// Writes the narrow form of each of the `len` values at `values` to `target`, in order; `false`
/// at the first value without one.
///
/// # Safety
/// `values` holds `len` initialized values, and `target` has room for `len` narrow values.
unsafe fn write_narrow(values: *const Value, target: *mut u32, len: usize) -> bool {
    for index in 0..len {
        // SAFETY: the caller's contract; `index` is below `len`.
        let Some(word) = unsafe { values.add(index).read() }.to_narrow() else {
            return false;
        };
        // SAFETY: as above.
        unsafe { target.add(index).write(word) };
    }
    true
}
