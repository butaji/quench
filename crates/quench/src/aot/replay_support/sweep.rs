//! The collector's sweep (`collector`): after a marking, each class run's stretches of dead cells go onto its class's
//! free list, each stretch of pages no live object holds (class runs with no live cell, dead large objects, pooled
//! pages) into the pool as one run, and the marks are cleared.

use super::{
    BITMAP_WORD_BITS, Heap, KINDS, PAGE_LARGE, PAGE_LARGE_BYTES, PAGE_MARK_WORDS, PAGE_POOLED,
    PAGE_SHIFT, WORD_SHIFT, cells_end, class_bytes,
};

impl Heap {
    /// Rebuilds the free lists and the pool from the marks, and clears the marks.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn sweep(&mut self) {
        unsafe {
            super::super::arena::swept();
            self.free = [0; KINDS];
            super::empty_runs();
            self.pool = 0;
            let pages = self.page_index(self.top);
            let (mut page, mut freed) = (0, 0);
            while page < pages {
                let (span, dead) = match *self.kinds.add(page) {
                    PAGE_POOLED => (1, true),
                    PAGE_LARGE | PAGE_LARGE_BYTES => self.sweep_large(page),
                    class => self.sweep_run(page, class),
                };
                if !dead && freed > 0 {
                    self.pool_pages(page - freed, freed);
                }
                freed = if dead { freed + span } else { 0 };
                page += span;
            }
            if freed > 0 {
                self.pool_pages(page - freed, freed);
            }
        }
    }

    /// Whether the object at `object` is marked; clears its mark.
    ///
    /// # Safety
    /// `object` is a heap address; the run's one thread owns the heap.
    unsafe fn take_mark(&mut self, object: usize) -> bool {
        unsafe {
            let bit = (object - self.base) >> WORD_SHIFT;
            let slot = self.marks.add(bit / BITMAP_WORD_BITS);
            let mask = 1u64 << (bit % BITMAP_WORD_BITS);
            let marked = *slot & mask != 0;
            *slot &= !mask;
            marked
        }
    }

    /// Whether the cell at `cell`, a heap address, is marked.
    ///
    /// # Safety
    /// `cell` is a heap address; the run's one thread owns the heap.
    unsafe fn marked(&self, cell: usize) -> bool {
        let bit = (cell - self.base) >> WORD_SHIFT;
        // SAFETY: the bitmap covers the heap.
        unsafe { *self.marks.add(bit / BITMAP_WORD_BITS) & (1u64 << (bit % BITMAP_WORD_BITS)) != 0 }
    }

    /// The next cell of `size` bytes in the page at `start` past the unmarked cell `cell`: past the rest of its mark
    /// word's span where that word holds no mark, so a dead stretch is passed a word at a time.
    ///
    /// # Safety
    /// `cell` is a heap address; the run's one thread owns the heap.
    unsafe fn next_marked_span(&self, start: usize, cell: usize, size: usize) -> usize {
        let bit = (cell - self.base) >> WORD_SHIFT;
        // SAFETY: the bitmap covers the heap.
        if unsafe { *self.marks.add(bit / BITMAP_WORD_BITS) } != 0 {
            return cell + size;
        }
        let span_end =
            self.base + (((bit / BITMAP_WORD_BITS + 1) * BITMAP_WORD_BITS) << WORD_SHIFT);
        start + (span_end - start + size - 1).checked_div(size).unwrap_or(1) * size
    }

    /// Sweeps the large object at page `first`: its span in pages, and whether it died (its pages to pool).
    ///
    /// # Safety
    /// `first` is a large object's first page; the run's one thread owns the heap.
    unsafe fn sweep_large(&mut self, first: usize) -> (usize, bool) {
        unsafe {
            let pages = *self.spans.add(first) as usize;
            (pages, !self.take_mark(self.base + (first << PAGE_SHIFT)))
        }
    }

    /// Sweeps the run of `class` at page `first`: each stretch of dead cells onto the free list as one entry (its first
    /// two words: the next entry and the stretch's end), then clears its marks. A stretch of a mark word's span with no
    /// mark is passed whole, so the work is the marks' words and the live cells, not every cell. Its pages, and whether
    /// none lives (its marks all clear), when its pages go to the pool.
    ///
    /// # Safety
    /// `first` is the first page of a run of `class`; the run's one thread owns the heap.
    unsafe fn sweep_run(&mut self, first: usize, kind: u8) -> (usize, bool) {
        unsafe {
            let (pages, class) = (self.run_pages(first, kind), usize::from(kind));
            let words = pages * PAGE_MARK_WORDS;
            let marks = self.marks.add(first * PAGE_MARK_WORDS);
            if core::slice::from_raw_parts(marks, words)
                .iter()
                .all(|word| *word == 0)
            {
                return (pages, true);
            }
            let size = class_bytes(class);
            let start = self.base + (first << PAGE_SHIFT);
            let end = cells_end(start, pages, size);
            let mut cell = start;
            while cell < end {
                if self.marked(cell) {
                    cell += size;
                    continue;
                }
                let run = cell;
                while cell < end && !self.marked(cell) {
                    cell = self.next_marked_span(start, cell, size).min(end);
                }
                *(run as *mut usize) = *self.free.as_ptr().add(class);
                *(run as *mut usize).add(1) = cell;
                *self.free.as_mut_ptr().add(class) = run;
            }
            core::ptr::write_bytes(marks, 0, words);
            (pages, false)
        }
    }
}
