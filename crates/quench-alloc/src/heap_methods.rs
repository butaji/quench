use super::*;

impl Heap {
    pub(crate) const fn empty() -> Self {
        Self {
            current: [ptr::null_mut(); CLASS_COUNT],
            partial: [ptr::null_mut(); CLASS_COUNT],
            empty: ptr::null_mut(),
            chunk_next: 0,
            chunk_end: 0,
            remote_pages: AtomicPtr::new(ptr::null_mut()),
            next_abandoned: ptr::null_mut(),
            decommitted: ptr::null_mut(),
            decommitted_len: 0,
            decommitted_cap: 0,
            taken: 0,
            taken_before: 0,
            released_at: None,
        }
    }

    /// A block of `class`, or null when no page can be had.
    #[inline(always)]
    pub(crate) unsafe fn allocate(&mut self, class: usize) -> *mut u8 {
        let page = self.current[class];
        if !page.is_null() {
            // SAFETY: `current` holds initialized pages of this class.
            let block = unsafe { take_block(page, class) };
            if !block.is_null() {
                return block;
            }
        }
        unsafe { self.allocate_slow(class) }
    }

    #[cold]
    pub(crate) unsafe fn allocate_slow(&mut self, class: usize) -> *mut u8 {
        // SAFETY: called by the heap's owner.
        unsafe { self.collect_remote() };
        let current = self.current[class];
        if !current.is_null() {
            // SAFETY: `current` holds initialized pages of this class.
            let block = unsafe { take_block(current, class) };
            if !block.is_null() {
                return block;
            }
        }
        let page = if !self.partial[class].is_null() {
            self.partial[class]
        } else {
            // SAFETY: a new page is reserved, writable memory.
            let page = unsafe { self.new_page() };
            if page.is_null() {
                return ptr::null_mut();
            }
            unsafe { init_page(page, class, self) };
            page
        };
        // SAFETY: the page is an initialized page of this heap and class, partial or fresh.
        unsafe { self.file_page(page, PageState::Current) };
        // SAFETY: the page was just made current for this class and has a free block.
        unsafe { take_block(page, class) }
    }

    /// Frees a block of one of this heap's pages, on its owner's thread.
    #[inline(always)]
    pub(crate) unsafe fn free(&mut self, page: *mut Page, block: *mut u8) {
        // SAFETY: the block came from `allocate` for the page's class, and the page is ours.
        unsafe {
            let free = block.cast::<FreeBlock>();
            (*free).next = (*page).free;
            (*page).free = free;
            (*page).used -= 1;
            self.settle(page);
        }
    }

    pub(crate) unsafe fn new_page(&mut self) -> *mut Page {
        self.taken += 1;
        let mut link: *mut *mut Page = &mut self.empty;
        // SAFETY: empty pages are linked through `next`.
        unsafe {
            while !(*link).is_null() {
                let page = *link;
                if is_quiescent(page) {
                    *link = (*page).next;
                    return page;
                }
                link = &mut (*page).next;
            }
        }
        if self.decommitted_len > 0 {
            self.decommitted_len -= 1;
            // SAFETY: entries below the length were written by `release_empty`.
            return unsafe { *self.decommitted.add(self.decommitted_len) } as *mut Page;
        }
        if self.chunk_next == self.chunk_end {
            let Some(chunk) = take_chunk() else {
                return ptr::null_mut();
            };
            // The reservation is page-aligned and chunks are whole pages.
            self.chunk_next = chunk;
            self.chunk_end = chunk + CHUNK_BYTES;
        }
        let page = self.chunk_next as *mut Page;
        self.chunk_next += PAGE_BYTES;
        page
    }
}
