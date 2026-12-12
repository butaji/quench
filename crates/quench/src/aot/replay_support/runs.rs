//! The collector's runs of pages (`collector`): a class carves a run of contiguous pages as one stretch of cells, and
//! the pool keeps the pages a sweep frees as runs, split as they are taken.

use super::{Heap, PAGE_POOLED, PAGE_SHIFT};

/// Words of a pooled run's head: the next run, then its pages.
const POOL_HEAD_WORDS: usize = 2;

impl Heap {
    /// At most `want` contiguous pages, counted as spent: the pool's first run or its head, else `want` from the heap's
    /// top. The pages and their count.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn take_pages(&mut self, want: usize) -> (usize, usize) {
        unsafe {
            let run = self.pool;
            let pages = if run == 0 {
                want
            } else {
                let [next, held] = *(run as *const [usize; POOL_HEAD_WORDS]);
                let pages = held.min(want);
                self.pool = if held > pages {
                    pool_head(run + (pages << PAGE_SHIFT), held - pages, next)
                } else {
                    next
                };
                *(run as *mut [usize; POOL_HEAD_WORDS]) = [0; POOL_HEAD_WORDS];
                pages
            };
            self.spent += (pages << PAGE_SHIFT) as isize;
            (if run == 0 { self.take_span(pages) } else { run }, pages)
        }
    }

    /// Gives the `pages` pages at `start` to `class`: each names the run's first page.
    ///
    /// # Safety
    /// The pages are heap pages no live object holds; the run's one thread owns the heap.
    pub(super) unsafe fn claim_run(&mut self, start: usize, pages: usize, class: usize) {
        let first = self.page_index(start);
        for page in first..first + pages {
            // SAFETY: the tables cover the heap.
            unsafe {
                *self.kinds.add(page) = class as u8;
                *self.spans.add(page) = first as u32;
            }
        }
    }

    /// The pages of `class`'s run at page `first`: those past it that name it as their first.
    ///
    /// # Safety
    /// `first` is the first page of a run of `class` below the heap's top; the run's one thread owns the heap.
    pub(super) unsafe fn run_pages(&self, first: usize, class: u8) -> usize {
        let pages = self.page_index(self.top);
        let mut page = first + 1;
        // SAFETY: the tables cover the heap.
        while page < pages
            && unsafe { *self.kinds.add(page) == class && *self.spans.add(page) as usize == first }
        {
            page += 1;
        }
        page - first
    }

    /// Puts the `pages` pages at page `first` in the pool as one run.
    ///
    /// # Safety
    /// The pages are heap pages no live object holds; the run's one thread owns the heap.
    pub(super) unsafe fn pool_pages(&mut self, first: usize, pages: usize) {
        unsafe {
            core::ptr::write_bytes(self.kinds.add(first), PAGE_POOLED, pages);
            self.pool = pool_head(self.base + (first << PAGE_SHIFT), pages, self.pool);
        }
    }
}

/// Writes the head of a pooled run of `pages` pages at `start`, linked to `next`: the run.
///
/// # Safety
/// The pages are pooled heap pages; the run's one thread owns the heap.
unsafe fn pool_head(start: usize, pages: usize, next: usize) -> usize {
    unsafe { *(start as *mut [usize; POOL_HEAD_WORDS]) = [next, pages] };
    start
}
