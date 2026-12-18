use super::*;

/// Growth multiplier when the off-page decommitted-address stack fills.
const DECOMMITTED_GROWTH_FACTOR: usize = 2;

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
        let keep = self.taken.max(self.taken_before);
        self.taken_before = self.taken;
        self.taken = 0;
        // SAFETY: caller owns `self`.
        unsafe { self.release_empty_keeping(now, keep) };
    }

    /// Returns every empty pool page to the kernel immediately, bypassing `PURGE_DELAY` and
    /// resetting the burst watermarks so phase spikes return pages straight after dropping.
    pub(super) unsafe fn release_all_empty(&mut self, now: Instant) {
        self.taken = 0;
        self.taken_before = 0;
        // SAFETY: caller owns `self`.
        unsafe { self.release_empty_keeping(now, 0) };
        self.released_at = None;
    }

    unsafe fn release_empty_keeping(&mut self, now: Instant, keep: usize) {
        self.released_at = Some(now);
        unsafe { self.collect_remote() };
        let first_returned = self.decommitted_len;
        self.unlink_surplus_empty(keep);
        if self.decommitted_len > first_returned {
            // SAFETY: the entries from `first_returned` were written into non-null `decommitted`.
            let returned = unsafe {
                std::slice::from_raw_parts_mut(
                    self.decommitted.add(first_returned),
                    self.decommitted_len - first_returned,
                )
            };
            returned.sort_unstable();
            release_runs(returned);
        }
    }

    /// Ensures room on the off-page decommitted address stack, growing geometrically if needed.
    fn ensure_decommitted_capacity(&mut self) -> bool {
        if self.decommitted_len < self.decommitted_cap {
            return true;
        }
        let Some(new_cap) = (if self.decommitted_cap == 0 {
            Some(INITIAL_DECOMMITTED_CAPACITY)
        } else {
            self.decommitted_cap.checked_mul(DECOMMITTED_GROWTH_FACTOR)
        }) else {
            return false;
        };
        let new_bytes = new_cap * std::mem::size_of::<usize>();
        // SAFETY: fresh anonymous mapping for the grown address stack.
        let mapped = unsafe {
            span::anon(
                new_bytes,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_NORESERVE,
            )
        };
        if mapped == libc::MAP_FAILED {
            return false;
        }
        let new_ptr: *mut usize = mapped.cast();
        if !self.decommitted.is_null() {
            // SAFETY: old buffer has `decommitted_cap` slots; new buffer is disjoint and larger.
            unsafe {
                std::ptr::copy_nonoverlapping(self.decommitted, new_ptr, self.decommitted_len);
                libc::munmap(
                    self.decommitted.cast(),
                    self.decommitted_cap * std::mem::size_of::<usize>(),
                );
            }
        }
        self.decommitted = new_ptr;
        self.decommitted_cap = new_cap;
        true
    }

    /// Unlinks the quiescent empty pages past the first `keep` and records them on the address
    /// stack, growing the stack so large working-set drops still return every idle page.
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
                if kept < keep {
                    kept += 1;
                    link = &mut (*page).next;
                    continue;
                }
                if !self.ensure_decommitted_capacity() {
                    break;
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
