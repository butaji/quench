//! The collector's sweep (`collector`): after a marking, each page's runs of dead cells go onto their class's free
//! list, each page with no live object and each dead large object's pages into the pool, and the marks are cleared.

use super::{
    cells, class_bytes, Heap, BITMAP_WORD_BITS, KINDS, PAGE_LARGE, PAGE_LARGE_BYTES,
    PAGE_MARK_WORDS, PAGE_POOLED, PAGE_SHIFT, WORD_SHIFT,
};

impl Heap {
    /// Rebuilds the free lists and the pool from the marks, and clears the marks.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn sweep(&mut self) {
        unsafe {
            self.free = [0; KINDS];
            self.cursor = [0; KINDS];
            self.end = [0; KINDS];
            self.pool = 0;
            let pages = self.page_index(self.top);
            let mut page = 0;
            while page < pages {
                page += match *self.kinds.add(page) {
                    PAGE_POOLED => self.pool_pages(page, 1),
                    PAGE_LARGE | PAGE_LARGE_BYTES => self.sweep_large(page),
                    class => self.sweep_page(page, usize::from(class)),
                };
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
        let span_end = self.base + ((bit / BITMAP_WORD_BITS + 1) * BITMAP_WORD_BITS << WORD_SHIFT);
        start + (span_end - start + size - 1).checked_div(size).unwrap_or(1) * size
    }

    /// Sweeps the large object at page `first`: kept where marked, else its pages pooled. Its span in pages.
    ///
    /// # Safety
    /// `first` is a large object's first page; the run's one thread owns the heap.
    unsafe fn sweep_large(&mut self, first: usize) -> usize {
        unsafe {
            let pages = *self.spans.add(first) as usize;
            let start = self.base + (first << PAGE_SHIFT);
            if self.take_mark(start) {
                return pages;
            }
            self.pool_pages(first, pages)
        }
    }

    /// Puts `pages` pages from `first` in the pool: their count.
    ///
    /// # Safety
    /// The pages are heap pages no live object holds; the run's one thread owns the heap.
    unsafe fn pool_pages(&mut self, first: usize, pages: usize) -> usize {
        unsafe {
            for page in first..first + pages {
                let start = self.base + (page << PAGE_SHIFT);
                *self.kinds.add(page) = PAGE_POOLED;
                *(start as *mut usize) = self.pool;
                self.pool = start;
            }
            pages
        }
    }

    /// Sweeps a page of `class`: each run of dead cells onto the free list as one entry (its first two words: the next
    /// entry and the run's end), or the whole page pooled where none lives (its marks all clear); then clears its
    /// marks. A stretch of a mark word's span with no mark is passed whole, so the work is the marks' words and the
    /// live cells, not every cell. One page.
    ///
    /// # Safety
    /// `page` is a page of `class`; the run's one thread owns the heap.
    unsafe fn sweep_page(&mut self, page: usize, class: usize) -> usize {
        unsafe {
            let size = class_bytes(class);
            let start = self.base + (page << PAGE_SHIFT);
            let marks = self.marks.add(page * PAGE_MARK_WORDS);
            if core::slice::from_raw_parts(marks, PAGE_MARK_WORDS)
                .iter()
                .all(|word| *word == 0)
            {
                return self.pool_pages(page, 1);
            }
            let end = start + cells(size) * size;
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
                self.spent += (cell - run) as isize;
            }
            core::ptr::write_bytes(marks, 0, PAGE_MARK_WORDS);
            1
        }
    }
}
