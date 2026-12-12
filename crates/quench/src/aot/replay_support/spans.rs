//! The collector's large objects (`collector`): an object past the size classes takes whole pages, a pooled page
//! where it takes one, else a span at the heap's top.

use super::{Heap, PAGE_BYTES, PAGE_LARGE, PAGE_LARGE_BYTES, PAGE_SHIFT, PAGE_SPANNED, clear};

impl Heap {
    /// `pages` fresh pages at the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn take_span(&mut self, pages: usize) -> usize {
        let start = self.top;
        if self.limit - start < pages << PAGE_SHIFT {
            super::super::system::exit(super::super::arena::OUT_OF_MEMORY);
        }
        self.top = start + (pages << PAGE_SHIFT);
        start
    }

    /// A large object of `bytes`: a span of whole pages (`large_span`).
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    #[cold]
    #[inline(never)]
    pub(super) unsafe fn large(&mut self, bytes: usize, collects: bool, scanned: bool) -> *mut u8 {
        unsafe {
            let pages = (bytes + PAGE_BYTES - 1) >> PAGE_SHIFT;
            if self.base == 0 {
                self.reserve();
            }
            if self.budget_spent() {
                self.collect_where(collects);
            }
            let start = self.large_span(pages, scanned);
            let first = self.page_index(start);
            *self.kinds.add(first) = if scanned {
                PAGE_LARGE
            } else {
                PAGE_LARGE_BYTES
            };
            *self.spans.add(first) = pages as u32;
            for page in first + 1..first + pages {
                *self.kinds.add(page) = PAGE_SPANNED;
                *self.spans.add(page) = first as u32;
            }
            start as *mut u8
        }
    }

    /// The pages of a large object of `pages`: a pooled page where it takes one, zeroed where the marking reads the
    /// object (`scanned`), else a fresh span at the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    unsafe fn large_span(&mut self, pages: usize, scanned: bool) -> usize {
        unsafe {
            if pages == 1 && self.pool != 0 {
                let (page, _) = self.take_pages(1);
                if scanned {
                    clear(page, PAGE_BYTES);
                }
                return page;
            }
            self.spent += (pages << PAGE_SHIFT) as isize;
            self.take_span(pages)
        }
    }
}
