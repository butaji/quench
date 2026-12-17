//! OS page return (`MADV_DONTNEED`) and lazy reinitialization for empty `SlotArena` slabs.

use super::{FreeSlotBitmap, SLOTS_PER_SLAB, Slot, SlotArena};

/// Completely free slabs kept committed as an allocation reserve to prevent madvise thrash.
const RESERVE_FREE_SLABS: usize = 1;

impl SlotArena {
    /// Returns completely empty `SlotArena` slabs past one reserve slab to the OS, and
    /// partitions `free_slabs` so committed slabs are popped before decommitted ones.
    pub(in crate::heap) fn return_free_pages(
        &mut self,
        free_by_slab: &[FreeSlotBitmap],
        free_slabs: &mut Vec<u32>,
    ) {
        let complete_slabs = self.len / SLOTS_PER_SLAB;
        if complete_slabs <= RESERVE_FREE_SLABS || self.reservation.peek().is_none() {
            return;
        }
        let mut kept_reserve = false;
        for slab in (0..complete_slabs).rev() {
            if free_by_slab
                .get(slab)
                .is_none_or(|free| free.len() != SLOTS_PER_SLAB)
            {
                continue;
            }
            if !kept_reserve && !self.is_slab_decommitted(slab) {
                kept_reserve = true;
                continue;
            }
            if !self.is_slab_decommitted(slab) {
                self.decommit_slab(slab);
            }
        }
        if self.decommitted_count != 0 {
            free_slabs
                .sort_unstable_by_key(|&slab| (!self.is_slab_decommitted(slab as usize), slab));
        }
    }

    /// Re-initializes a slab whose pages were previously `MADV_DONTNEED`ed before handing slots
    /// out to the allocator.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn recommit_slab(&mut self, slab: usize) {
        if self.is_slab_decommitted(slab) {
            self.recommit_decommitted_slab(slab);
        }
    }

    fn decommit_slab(&mut self, slab: usize) {
        let page = crate::heap::budget::page_bytes();
        let slab_bytes = SLOTS_PER_SLAB * size_of::<Slot>();
        // SAFETY: `slab < self.len / SLOTS_PER_SLAB`, so all `SLOTS_PER_SLAB` slots lie inside
        // the committed prefix of `self.reservation`.
        let start = unsafe { self.base().add(slab * SLOTS_PER_SLAB) } as usize;
        let end = start + slab_bytes;
        let aligned_start = start.next_multiple_of(page);
        let aligned_end = (end / page) * page;
        if aligned_end <= aligned_start {
            return;
        }
        // SAFETY: every slot in `slab` is `Slot { cell: None }`, and `aligned_start..aligned_end`
        // lies strictly inside `slab`'s mapped pages.
        unsafe {
            crate::heap::records::return_pages(
                aligned_start as *mut u8,
                aligned_end - aligned_start,
            );
        }
        self.decommitted_slabs.insert_growing(slab);
        self.decommitted_count += 1;
    }

    #[cold]
    #[inline(never)]
    pub(super) fn recommit_decommitted_slab(&mut self, slab: usize) {
        self.decommitted_slabs.remove(slab);
        self.decommitted_count -= 1;
        let count = self.slab_slot_len(slab);
        let offset = slab * SLOTS_PER_SLAB;
        let base = self.base();
        // SAFETY: `slab` lies within `0..self.len` and stays `PROT_READ | PROT_WRITE`; `ptr::write`
        // initializes zeroed pages to `Slot { cell: None }` without dropping uninitialized bytes.
        for slot_offset in 0..count {
            unsafe { base.add(offset + slot_offset).write(Slot { cell: None }) };
        }
    }
}
