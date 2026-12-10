//! Record allocation: the allocation cursor, the free-word scan, and the lookup of live records.

use super::*;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// A dense identity claimed with no value written (the Value tag carries it): its record is
    /// uninitialized, to be written before the next safepoint (`try_insert` writes it at once).
    #[inline(always)]
    pub(in crate::heap) fn claim_uninit(&mut self) -> Option<RecordId> {
        // The common allocation, inline: an id from the loaded free word, else the next fresh id
        // in a block that exists; `claim_slow` names no value (no address of the caller's stack).
        let id = if self.free_word != 0 {
            self.take_free_word_id()
        } else if self.free_cursor == 0
            && self.is_reserved()
            && (self.next_id as usize) < self.reserved
            && Self::split_id(self.next_id).0 < self.blocks.len()
        {
            let id = self.next_id;
            let (block_index, record_index) = Self::split_id(id);
            if !self.claim_block(block_index, record_index) {
                return None;
            }
            self.next_id += 1;
            id
        } else {
            self.claim_slow()?
        };
        self.live += 1;
        Some(id)
    }

    /// `claim_uninit` without its slow path: `None`, with nothing claimed, wherever that would run.
    #[inline(always)]
    pub(in crate::heap) fn claim_uninit_quick(&mut self) -> Option<RecordId> {
        let id = if self.free_word != 0 {
            self.take_free_word_id()
        } else if self.free_cursor == 0
            && self.is_reserved()
            && (self.next_id as usize) < self.reserved
            && Self::split_id(self.next_id).0 < self.blocks.len()
        {
            let id = self.next_id;
            let (block_index, record_index) = Self::split_id(id);
            if !self.claim_block(block_index, record_index) {
                return None;
            }
            self.next_id += 1;
            id
        } else {
            return None;
        };
        self.live += 1;
        Some(id)
    }

    #[inline(always)]
    pub(in crate::heap) fn record_ptr(&mut self, id: RecordId) -> *mut T {
        unsafe { self.base.as_ptr().add(id as usize).cast::<T>() }
    }

    #[inline(always)]
    pub(in crate::heap) fn try_insert(&mut self, value: T) -> Result<RecordId, T> {
        let Some(id) = self.claim_uninit() else {
            return Err(value);
        };
        // SAFETY: the occupancy bit claims this previously uninitialized id, in the reserved
        // range (a free word and a block exist only after reservation).
        unsafe {
            self.base
                .as_ptr()
                .add(id as usize)
                .write(MaybeUninit::new(value));
        };
        Ok(id)
    }

    /// The next id of the cursor's run, bumped (the staged `bump::cursor_take` row): the inline
    /// allocation, with no occupancy write (the refill occupied the run). `None` once spent.
    #[inline(always)]
    pub(in crate::heap) fn cursor_take(&mut self) -> Option<RecordId> {
        let mut stage = crate::staged::Concrete::new(core::ptr::null());
        crate::staged::bump::cursor_take(&mut stage, (&raw mut self.cursor) as u64, ())
            .map(|id| id as RecordId)
    }

    /// Claims the rest of the block the high water mark is in as the cursor's run, occupying
    /// it, and returns the run's length (the allocation charge it carries). `None` where the
    /// run cannot be fresh: a hole or loaded free word is still to reuse (the free scan takes
    /// those first), the space is a hole space, or the range is not reserved or full.
    #[cold]
    #[inline(never)]
    pub(in crate::heap) fn cursor_refill(&mut self) -> Option<usize> {
        debug_assert!(
            self.cursor.next == self.cursor.limit,
            "a run is refilled once spent"
        );
        if HOLE != 0 || self.free_word != 0 || self.free_cursor != 0 || !self.ensure_reserved() {
            return None;
        }
        let start = self.next_id as usize;
        if start >= self.reserved {
            return None;
        }
        let (block_index, first) = Self::split_id(self.next_id);
        let end = ((block_index + 1) * RECORDS_PER_BLOCK).min(self.reserved);
        self.add_blocks_through(block_index);
        let run = end - start;
        self.blocks[block_index].set_occupancy_range(first, first + run, true);
        self.dirty.insert(block_index);
        self.cursor = RecordCursor {
            next: start as RecordId,
            limit: end as RecordId,
        };
        self.next_id = end as RecordId;
        self.live += run;
        Some(run)
    }

    /// Frees the unallocated rest of the cursor's run and empties the cursor, returning how many
    /// ids that was. Every collection calls it first (`Heap::retire_record_cursors`), so occupancy
    /// names only initialized records when the sweep and the marks read it.
    pub(in crate::heap) fn retire_cursor(&mut self) -> usize {
        let RecordCursor { next, limit } = std::mem::take(&mut self.cursor);
        if next >= limit {
            return 0;
        }
        // A run lies within one block: `cursor_refill` never crosses a block boundary.
        let (block_index, first) = Self::split_id(next);
        let count = (limit - next) as usize;
        self.blocks[block_index].set_occupancy_range(first, first + count, false);
        // A tail at the high water mark is never used: the high water falls back to it, so no
        // hole is left for the free scan to reuse one id at a time.
        if limit == self.next_id {
            self.next_id = next;
        }
        self.live -= count;
        count
    }

    /// Whether `id` lies in the cursor's run and is not yet allocated (occupied, unallocated).
    #[inline(always)]
    pub(super) fn in_unallocated_run(cursor: RecordCursor, id: RecordId) -> bool {
        cursor.next <= id && id < cursor.limit
    }

    /// A fresh id for a record the caller initializes before any safepoint: the cursor's next,
    /// else the first id of a new run (`cursor_refill`), else the per-id claim. Allocation charges
    /// `allocated` per run here (one unit per id a run holds) and per id on the per-id path, which
    /// is the pacing approximation: a run is charged when it is claimed, and the unallocated rest
    /// of it is refunded at the next collection (`retire_cursor`). `None` only where the space is full.
    #[inline(always)]
    pub(in crate::heap) fn bump_id(&mut self, allocated: &mut usize) -> Option<RecordId> {
        if let Some(id) = self.cursor_take() {
            return Some(id);
        }
        // A swept space reuses its holes one id at a time: an id of the loaded free word, as
        // `claim_uninit` takes it, inline. Behind the cold call it was 84% of V8-v7 Splay's
        // allocations, about 45 instructions each.
        if self.free_word != 0 {
            *allocated += 1;
            self.live += 1;
            return Some(self.take_free_word_id());
        }
        self.bump_id_slow(allocated)
    }

    /// `bump_id` where the cursor is spent: a new run, or the per-id claim where a run cannot be made.
    #[cold]
    #[inline(never)]
    fn bump_id_slow(&mut self, allocated: &mut usize) -> Option<RecordId> {
        // Holes are reused first (the free words, then the free scan), one id at a time.
        if self.free_word == 0 && self.free_cursor == 0 {
            if let Some(run) = self.cursor_refill() {
                *allocated += run;
                return self.cursor_take();
            }
        }
        let id = self.claim_uninit()?;
        *allocated += 1;
        Some(id)
    }

    /// Claims the highest id of the loaded free word, whose bits name unoccupied ids of one
    /// occupancy word, with no test of the id it already proved free; hints the next one.
    #[inline(always)]
    fn take_free_word_id(&mut self) -> RecordId {
        debug_assert_ne!(self.free_word, 0);
        let bit = OCCUPANCY_WORD_BITS - 1 - self.free_word.leading_zeros() as usize;
        let mask = 1_u64 << bit;
        self.free_word &= !mask;
        prefetch::next_free_record(self.base.as_ptr(), self.free_word_base, self.free_word);
        // SAFETY: `free_word_occupied` names the occupancy word the nonzero free word came from,
        // in a block that has not moved since (see the field).
        let word = unsafe { &mut *self.free_word_occupied };
        debug_assert_eq!(*word & mask, 0, "a free-word bit names an unoccupied id");
        *word |= mask;
        self.free_word_base + bit as RecordId
    }

    /// `try_insert`'s claim of an unoccupied id when it reserves the range, adds a block or
    /// loads a free word; `None` when no id is free.
    #[inline(never)]
    fn claim_slow(&mut self) -> Option<RecordId> {
        if !self.ensure_reserved() {
            return None;
        }
        if self.free_word == 0 && self.free_cursor != 0 {
            self.load_free_word();
        }
        if self.free_word != 0 {
            return Some(self.take_free_word_id());
        }
        if HOLE != 0 && self.next_id as usize == HOLE {
            self.next_id = (HOLE_SPAN_FACTOR * HOLE) as RecordId;
        }
        let id = self.next_id;
        if id as usize >= self.reserved {
            return None;
        }
        // The id after the last one a space may hold; `CAPACITY` is below `u32::MAX`, so it fits.
        let following = id.checked_add(1)?;
        let (block_index, record_index) = Self::split_id(id);
        self.add_blocks_through(block_index);
        if !self.claim_block(block_index, record_index) {
            return None;
        }
        self.next_id = following;
        Some(id)
    }

    /// Whether `id` lies in the ids `HOLE` keeps out of use.
    #[inline(always)]
    pub(in crate::heap) const fn in_hole(id: RecordId) -> bool {
        HOLE != 0 && id as usize >= HOLE && (id as usize) < HOLE_SPAN_FACTOR * HOLE
    }

    /// `RecordBlock::claim` on the block at `block_index`, which marks the block dirty.
    #[inline(always)]
    fn claim_block(&mut self, block_index: usize, record_index: usize) -> bool {
        let claimed = self.blocks[block_index].claim(record_index);
        if claimed {
            self.dirty.insert(block_index);
        }
        claimed
    }

    /// Adds blocks until `block_index` exists; a block of the hole withholds every id.
    fn add_blocks_through(&mut self, block_index: usize) {
        while self.blocks.len() <= block_index {
            let mut block = RecordBlock::new();
            if Self::in_hole((self.blocks.len() * RECORDS_PER_BLOCK) as RecordId) {
                block.withheld = [u64::MAX; BLOCK_WORDS];
            }
            self.blocks.push(block);
            self.dirty.grow(self.blocks.len());
        }
    }

    /// Whether the block at `block_index` may give its pages back: no id of it is in use, and a
    /// record was written in it since its pages were last returned.
    #[inline]
    pub(super) fn returnable(&self, block_index: usize) -> bool {
        self.dirty.contains(block_index) && !self.blocks[block_index].in_use()
    }

    /// Places `value` at `id`, as a snapshot restores it (`crate::snapshot`): ids arrive in
    /// increasing order, each marked (old), as after a full collection; the ids skipped are
    /// reusable once `finish_snapshot_inserts` runs. `false` when the id cannot be placed.
    pub(in crate::heap) fn insert_snapshot(&mut self, id: RecordId, value: T) -> bool {
        if !self.ensure_reserved()
            || id as usize >= self.reserved
            || id < self.next_id
            || Self::in_hole(id)
        {
            return false;
        }
        let (block_index, record_index) = Self::split_id(id);
        self.add_blocks_through(block_index);
        if !self.claim_block(block_index, record_index) {
            return false;
        }
        // SAFETY: the occupancy bit claims this previously uninitialized id.
        unsafe {
            self.base
                .as_ptr()
                .add(id as usize)
                .write(MaybeUninit::new(value))
        };
        self.blocks[block_index].mark(record_index);
        self.next_id = id + 1;
        self.live += 1;
        true
    }

    /// Makes the ids `insert_snapshot` skipped reusable, scanning down from the high water.
    pub(in crate::heap) fn finish_snapshot_inserts(&mut self) {
        self.free_cursor = self.next_id;
        self.free_word = 0;
        self.young_floor = self.next_id;
    }

    /// The first id never used: a snapshot restores the space up to it.
    pub(in crate::heap) fn high_water_id(&self) -> RecordId {
        self.next_id
    }

    /// Loads the occupancy word holding the highest reusable ID below `free_cursor` and moves
    /// the cursor to that word's start, or to 0 when no reusable ID remains.
    #[inline(never)]
    fn load_free_word(&mut self) {
        let Some(id) = self.highest_free_before(self.free_cursor) else {
            self.free_cursor = 0;
            return;
        };
        let (block_index, record_index) = Self::split_id(id);
        let word_index = record_index / OCCUPANCY_WORD_BITS;
        let bit = record_index % OCCUPANCY_WORD_BITS;
        let below_and_at = u64::MAX >> (OCCUPANCY_WORD_BITS - 1 - bit);
        // A claim from the loaded word writes the id's record without `claim_block`.
        self.dirty.insert(block_index);
        let block = &mut self.blocks[block_index];
        self.free_word = !(block.occupied[word_index] | block.withheld[word_index]) & below_and_at;
        self.free_word_occupied = &raw mut block.occupied[word_index];
        self.free_word_base = id - bit as RecordId;
        self.free_cursor = self.free_word_base;
        self.young_words.push(self.free_word_base);
    }

    /// Starts loading record `id`'s first cache line, for a read soon after.
    #[inline(always)]
    pub(in crate::heap) fn prefetch(&self, id: RecordId) {
        // SAFETY: a prefetch reads nothing; the address is within the space's reservation.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            use std::arch::x86_64::{_MM_HINT_T0, _mm_prefetch};
            _mm_prefetch::<_MM_HINT_T0>(self.base.as_ptr().add(id as usize).cast::<i8>());
        }
        #[cfg(not(target_arch = "x86_64"))]
        let _ = id;
    }

    /// # Safety
    /// `id` must come from a live direct Value of this record family. Sweep removes the
    /// record only after all weak owners have been pruned.
    #[inline(always)]
    pub(in crate::heap) unsafe fn get_live(&self, id: RecordId) -> &T {
        debug_assert!(
            self.is_occupied(id),
            "live slot names an initialized record"
        );
        // SAFETY: guaranteed by the caller's live-slot invariant.
        unsafe { (*self.base.as_ptr().add(id as usize)).assume_init_ref() }
    }

    /// # Safety
    /// `id` must come from a live direct Value of this record family, and
    /// the caller must have exclusive access to the heap.
    /// Mutable access for the mutator. This is the record write barrier: an old (marked)
    /// record is unmarked and logged once, so the next minor collection traces it again.
    ///
    /// # Safety
    /// As for `get_live_mut_unbarriered`.
    #[inline(always)]
    pub(in crate::heap) unsafe fn get_live_mut(
        &mut self,
        id: RecordId,
        properties: &crate::value_vec::ValueArena,
    ) -> &mut T
    where
        T: TraceRecord,
    {
        self.barrier(id, properties);
        // SAFETY: the caller's contract.
        unsafe { self.get_live_mut_unbarriered(id) }
    }

    /// Mutable access for a store of `stored` into the record. Only a heap reference can
    /// make an old record point at a young one, so other values skip the generational
    /// barrier.
    ///
    /// # Safety
    /// As for `get_live_mut_unbarriered`.
    #[inline(always)]
    pub(in crate::heap) unsafe fn get_live_mut_storing(
        &mut self,
        id: RecordId,
        stored: Value,
        properties: &crate::value_vec::ValueArena,
    ) -> &mut T
    where
        T: TraceRecord,
    {
        if self.rc {
            self.rc_barrier(id, properties);
        } else if stored.heap_index().is_some() {
            self.remember(id);
        }
        // SAFETY: the caller's contract.
        unsafe { self.get_live_mut_unbarriered(id) }
    }
}
