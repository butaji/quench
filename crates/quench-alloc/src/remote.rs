use super::*;

/// Whether no remote free is still touching `page` or has it queued on its owner.
pub(crate) unsafe fn is_quiescent(page: *mut Page) -> bool {
    // SAFETY: `page` is a resident page header of its owner heap.
    unsafe {
        (*page).remote_inflight.load(Ordering::Acquire) == 0
            && !(*page).remote_queued.load(Ordering::Acquire)
    }
}

impl Heap {
    /// Merges the blocks other threads freed to this heap's pages.
    pub(super) unsafe fn collect_remote(&mut self) {
        let mut page = self.remote_pages.swap(ptr::null_mut(), Ordering::Acquire);
        while !page.is_null() {
            // SAFETY: queued pages are this heap's; the queue link is read before the page
            // may be queued again.
            unsafe {
                let next = (*page).remote_next.load(Ordering::Relaxed);
                // Cleared before the blocks are taken: a free pushed after the swap below
                // queues the page again.
                (*page).remote_queued.store(false, Ordering::SeqCst);
                let mut block = (*page).remote_free.swap(ptr::null_mut(), Ordering::SeqCst);
                if !block.is_null() {
                    while !block.is_null() {
                        let following = (*block).next;
                        (*block).next = (*page).free;
                        (*page).free = block;
                        (*page).used -= 1;
                        block = following;
                    }
                    self.settle(page);
                }
                page = next;
            }
        }
    }
}

/// Frees a block of a page another heap owns: the block joins the page's `remote_free`, and
/// the page its owner's `remote_pages` unless it is queued already.
pub(super) unsafe fn free_remote(page: *mut Page, block: *mut u8) {
    // SAFETY: the block is allocated from `page`, whose owner heap outlives its pages,
    // and `remote_inflight` prevents `page` from being recycled or decommitted until we finish.
    unsafe {
        (*page).remote_inflight.fetch_add(1, Ordering::Acquire);
        let free = block.cast::<FreeBlock>();
        let mut head = (*page).remote_free.load(Ordering::Relaxed);
        loop {
            (*free).next = head;
            match (*page).remote_free.compare_exchange_weak(
                head,
                free,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => head = actual,
            }
        }
        if !(*page).remote_queued.swap(true, Ordering::SeqCst) {
            let pages = &(*(*page).owner).remote_pages;
            let mut head = pages.load(Ordering::Relaxed);
            loop {
                (*page).remote_next.store(head, Ordering::Relaxed);
                match pages.compare_exchange_weak(head, page, Ordering::Release, Ordering::Relaxed)
                {
                    Ok(_) => break,
                    Err(actual) => head = actual,
                }
            }
        }
        (*page).remote_inflight.fetch_sub(1, Ordering::Release);
    }
}
