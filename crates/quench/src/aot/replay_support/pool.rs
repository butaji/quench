//! The collector's page pool (`collector`): the pages no object holds, kept as runs of adjacent pages. The sweep
//! rebuilds it in page order, so a page next to the last run joins it; a small class's page comes off the first run,
//! and a large object takes the first run that holds its span before the heap's top grows (`large`).

use super::{Heap, PAGE_BYTES, PAGE_POOLED, PAGE_SHIFT};

impl Heap {
    /// A page: from the pool, or the heap's top.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn take_page(&mut self) -> usize {
        unsafe {
            self.spent += PAGE_BYTES as isize;
            match self.take_pooled_page() {
                0 => self.take_span(1),
                page => page,
            }
        }
    }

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

    /// Puts `pages` pages from `first` in the pool, joining the run they follow: their count.
    ///
    /// # Safety
    /// The pages are heap pages no live object holds, past every pooled page; the run's one thread owns the heap.
    pub(super) unsafe fn pool_pages(&mut self, first: usize, pages: usize) -> usize {
        unsafe {
            for page in first..first + pages {
                *self.kinds.add(page) = PAGE_POOLED;
            }
            let head = self.pool;
            if head != 0 {
                let at = self.page_index(head);
                let run = *self.spans.add(at) as usize;
                if at + run == first {
                    *self.spans.add(at) = (run + pages) as u32;
                    return pages;
                }
            }
            let start = self.base + (first << PAGE_SHIFT);
            *(start as *mut usize) = head;
            *self.spans.add(first) = pages as u32;
            self.pool = start;
            pages
        }
    }

    /// A pooled page, off the first run, its link word cleared; 0 where the pool is empty.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn take_pooled_page(&mut self) -> usize {
        unsafe {
            let page = self.pool;
            if page != 0 {
                let link = core::ptr::addr_of_mut!(self.pool);
                self.carve(link, page, 1);
                *(page as *mut usize) = 0;
            }
            page
        }
    }

    /// A pooled span of `pages` pages, zeroed as fresh pages are: the first run that holds it; 0 for none.
    ///
    /// # Safety
    /// The run's one thread owns the heap.
    pub(super) unsafe fn take_pooled_span(&mut self, pages: usize) -> usize {
        unsafe {
            let mut link = core::ptr::addr_of_mut!(self.pool);
            while *link != 0 {
                let run = *link;
                if *self.spans.add(self.page_index(run)) as usize >= pages {
                    self.carve(link, run, pages);
                    core::ptr::write_bytes(run as *mut u8, 0, pages << PAGE_SHIFT);
                    return run;
                }
                link = run as *mut usize;
            }
            0
        }
    }

    /// Takes `pages` pages off the front of the run at `run`, which `link` names: the rest of it, if any, takes its
    /// place in the list.
    ///
    /// # Safety
    /// `run` is a pooled run of at least `pages` pages that `link` holds; the run's one thread owns the heap.
    unsafe fn carve(&mut self, link: *mut usize, run: usize, pages: usize) {
        unsafe {
            let at = self.page_index(run);
            let rest = *self.spans.add(at) as usize - pages;
            let next = *(run as *const usize);
            if rest == 0 {
                *link = next;
                return;
            }
            let remaining = run + (pages << PAGE_SHIFT);
            *(remaining as *mut usize) = next;
            *self.spans.add(at + pages) = rest as u32;
            *link = remaining;
        }
    }
}
