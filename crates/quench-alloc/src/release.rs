use super::*;

impl Heap {
    /// Returns the empty pool's pages past those the last two intervals took to the kernel,
    /// recording them in `decommitted`, unless this heap returned pages less than
    /// `PURGE_DELAY` before `now`. Two intervals, as a full collection's boundaries release
    /// back to back: the second interval took almost nothing, and the cycle's own pages would
    /// leave with the burst's. Adjacent pages leave in one call.
    pub(super) unsafe fn release_empty(&mut self, now: Instant) {
        if self
            .released_at
            .is_some_and(|last| now.duration_since(last) < PURGE_DELAY)
        {
            return;
        }
        self.released_at = Some(now);
        let keep = self.taken.max(self.taken_before);
        self.taken_before = self.taken;
        self.taken = 0;
        if !self.map_decommitted_stack() {
            return;
        }
        unsafe { self.collect_remote() };
        let first_returned = self.decommitted_len;
        self.unlink_surplus_empty(keep);
        // SAFETY: the entries from `first_returned` were written above.
        let returned = unsafe {
            std::slice::from_raw_parts_mut(
                self.decommitted.add(first_returned),
                self.decommitted_len - first_returned,
            )
        };
        returned.sort_unstable();
        release_runs(returned);
    }

    /// Maps the address stack that records decommitted pages, on first use. False when the
    /// mapping fails.
    fn map_decommitted_stack(&mut self) -> bool {
        if !self.decommitted.is_null() {
            return true;
        }
        // SAFETY: a fresh anonymous mapping for the address stack, faulted as it grows.
        let mapped = unsafe {
            libc::mmap(
                ptr::null_mut(),
                DECOMMITTED_CAPACITY * std::mem::size_of::<usize>(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
                -1,
                0,
            )
        };
        if mapped == libc::MAP_FAILED {
            return false;
        }
        self.decommitted = mapped.cast();
        true
    }

    /// Unlinks the empty pages past the first `keep` and records them on the address stack,
    /// as far as it has room.
    fn unlink_surplus_empty(&mut self, keep: usize) {
        let mut kept = 0;
        let mut link: *mut *mut Page = &mut self.empty;
        // SAFETY: empty pages are linked through `next` and none is in use.
        unsafe {
            while !(*link).is_null() {
                let page = *link;
                if !is_quiescent(page) {
                    link = &mut (*page).next;
                    continue;
                }
                if kept < keep || self.decommitted_len == DECOMMITTED_CAPACITY {
                    kept += 1;
                    link = &mut (*page).next;
                    continue;
                }
                *link = (*page).next;
                *self.decommitted.add(self.decommitted_len) = page as usize;
                self.decommitted_len += 1;
            }
        }
    }
}

/// Returns each run of adjacent, address-sorted empty pages to the kernel in one call.
fn release_runs(returned: &[usize]) {
    // An empty pool's page has no block in use, so the kernel may take its contents; it
    // comes back zeroed, and `init_page` writes its header before any block is used.
    for run in returned.chunk_by(|page, next| page + PAGE_BYTES == *next) {
        // SAFETY: a run of whole, adjacent empty pages of this heap.
        unsafe {
            libc::madvise(
                run[0] as *mut libc::c_void,
                run.len() * PAGE_BYTES,
                libc::MADV_DONTNEED,
            )
        };
    }
}
