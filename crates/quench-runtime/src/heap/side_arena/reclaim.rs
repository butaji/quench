//! Coalescing, top-lowering, large-run reuse, and OS page return for `SideArena<T>`.

use super::*;

/// Minimum idle bucket vector capacity retained without shrinking after page return.
const FREE_BUCKET_KEEP_CAPACITY: usize = 64;
/// Per-arena warm headroom kept committed across tail and interior freed runs so steady-state
/// arenas reuse pages without `MADV_DONTNEED` / zero-fault thrashing while returning multi-MB spikes.
const WARM_KEEP_BYTES: usize = 512 << 10;

type CoalescedInterval = (u32, u32, Option<usize>);

fn tail_decommit_start(top: u32, elem_bytes: usize, page: usize) -> usize {
    (top as usize)
        .saturating_mul(elem_bytes)
        .saturating_add(WARM_KEEP_BYTES)
        .next_multiple_of(page)
}

impl<T: Relocatable> SideArena<T> {
    /// Returns a reusable run (>= `extent`) from `free_large`, leaving any remainder in
    /// `free_large` at the back for O(1) sequential carving.
    pub(super) fn alloc_from_large(&self, extent: u32) -> Option<u32> {
        let mut large = self.free_large.borrow_mut();
        let position = large.iter().rposition(|&(_, span)| span >= extent)?;
        let (start, span) = large.swap_remove(position);
        if span > extent {
            large.push((start + extent, span - extent));
        }
        Some(start)
    }

    /// Returns a run past `MAX_CLASS` to the arena: lowers `top` when contiguous, else stores it
    /// in `free_large`.
    pub(super) fn release_large(&self, start: u32, extent: u32) {
        if start + extent == self.top.get() {
            self.top.set(start);
        } else {
            self.free_large.borrow_mut().push((start, extent));
        }
    }

    /// Moves all runs held in `free_large` into exact snapshot free buckets before imaging.
    pub(super) fn flush_large_for_image(&self) {
        let mut large = self.free_large.borrow_mut();
        if large.is_empty() {
            return;
        }
        let mut free = self.free.borrow_mut();
        for (mut start, mut len) in large.drain(..) {
            while len > MAX_CLASS as u32 {
                let step = MAX_CLASS as u32;
                push_free_interval_bucketed(&mut free, start, step);
                start += step;
                len -= step;
            }
            push_free_interval_bucketed(&mut free, start, len);
        }
    }

    /// Coalesces freed runs, lowers `top` down to at most `floor_elems`, returns whole dead
    /// pages past `WARM_KEEP_BYTES` to the OS via `MADV_DONTNEED`, and repopulates free lists.
    pub(in crate::heap) fn return_free_pages(&mut self, floor_elems: u32) {
        let top = self.top.get();
        let old_hw = *self.high_water.get_mut();
        let elem_bytes = size_of::<T>();
        let page = crate::heap::budget::page_bytes();
        let hw_excess = old_hw > top
            && elem_bytes > 0
            && (old_hw as usize).saturating_mul(elem_bytes).next_multiple_of(page)
                > tail_decommit_start(top, elem_bytes, page);
        if *self.released_since_trim.get_mut() == 0 && !hw_excess {
            return;
        }
        let mut intervals = self.take_coalesced_intervals();
        let new_top = trim_top(&mut intervals, top, floor_elems);
        let new_hw = self.decommit_freed_ranges(new_top, old_hw, &intervals);
        self.restore_coalesced_intervals(&intervals);
        self.top.set(new_top);
        *self.high_water.get_mut() = new_hw;
        *self.released_since_trim.get_mut() = 0;
    }

    fn take_coalesced_intervals(&mut self) -> Vec<CoalescedInterval> {
        let mut raw = Vec::new();
        for (bucket, list) in self.free.get_mut().iter_mut().enumerate() {
            let extent = RunClass::extent(bucket) as u32;
            for start in list.drain(..) {
                raw.push((start, start + extent, Some(bucket)));
            }
        }
        for (start, len) in self.free_large.get_mut().drain(..) {
            raw.push((start, start + len, None));
        }
        coalesce_sorted_intervals(raw)
    }

    fn decommit_freed_ranges(
        &self,
        new_top: u32,
        old_hw: u32,
        interior: &[CoalescedInterval],
    ) -> u32 {
        let Some(base) = self.backing.base_ptr() else {
            return old_hw.max(new_top);
        };
        let page = crate::heap::budget::page_bytes();
        let elem_bytes = size_of::<T>();
        let max_bytes = (self.backing.reserved_bytes() / page) * page;
        if elem_bytes == 0 || max_bytes == 0 {
            return old_hw.max(new_top);
        }
        let mut warm_budget = WARM_KEEP_BYTES;
        let new_hw = decommit_tail::<T>(base, new_top, old_hw, page, max_bytes, &mut warm_budget);
        for &(s, e, _) in interior {
            if ((e - s) as usize).saturating_mul(elem_bytes) >= page {
                let start = (s as usize).saturating_mul(elem_bytes).next_multiple_of(page);
                let end = (((e as usize).saturating_mul(elem_bytes) / page) * page).min(max_bytes);
                decommit_above_warm(base, start, end, page, &mut warm_budget);
            }
        }
        new_hw
    }

    fn restore_coalesced_intervals(&mut self, intervals: &[CoalescedInterval]) {
        let page = crate::heap::budget::page_bytes();
        let elem_bytes = size_of::<T>();
        let free = self.free.get_mut();
        let large = self.free_large.get_mut();
        for &(start, end, orig_bucket) in intervals {
            let span = end - start;
            if let Some(bucket) = orig_bucket
                && (span as usize).saturating_mul(elem_bytes) < page
            {
                free[bucket].push(start);
            } else {
                large.push((start, span));
            }
        }
        for bucket in free.iter_mut() {
            if bucket.is_empty() && bucket.capacity() > FREE_BUCKET_KEEP_CAPACITY {
                bucket.shrink_to_fit();
            }
        }
    }
}

impl ArenaKind {
    /// Earliest writable element index of this arena (`1` for sentinel `NO_PART`, or past
    /// preallocated static headers in `ElementArena`).
    pub(crate) const fn floor_elems(self) -> u32 {
        match self {
            Self::Elements => {
                (1 + 2 * crate::heap::element_arena::ELEMENT_RUN_HEADER_WORDS) as u32
            }
            _ => 1,
        }
    }
}

impl<T: Relocatable> Default for SideArena<T> {
    fn default() -> Self {
        Self {
            backing: Backing::new(),
            top: Cell::new(1),
            free: RefCell::default(),
            free_large: RefCell::default(),
            high_water: Cell::new(1),
            released_since_trim: Cell::new(0),
        }
    }
}

impl<T: Relocatable> ArenaImage for SideArena<T> {
    fn used_image(&self) -> (&[u8], Ref<'_, Vec<Vec<u32>>>) {
        self.image()
    }

    fn restore_image(&mut self, pages: ImagePages<'_>, free: Vec<Vec<u32>>) -> Option<()> {
        self.map_image(pages, free)
    }

    fn return_free_pages(&mut self, floor: u32) {
        SideArena::return_free_pages(self, floor);
    }
}

fn decommit_tail<T>(
    base: *mut u8,
    new_top: u32,
    old_hw: u32,
    page: usize,
    max_bytes: usize,
    warm_budget: &mut usize,
) -> u32 {
    let hw = old_hw.max(new_top);
    let elem_bytes = size_of::<T>();
    if old_hw <= new_top {
        return hw;
    }
    let tail_base = (new_top as usize).saturating_mul(elem_bytes).next_multiple_of(page);
    let tail_end = (old_hw as usize).saturating_mul(elem_bytes).next_multiple_of(page).min(max_bytes);
    if tail_end <= tail_base {
        return hw;
    }
    let keep = (tail_end - tail_base).min((*warm_budget / page) * page);
    *warm_budget -= keep;
    let start = tail_base + keep;
    if tail_end > start {
        decommit_span(base, start, tail_end);
        let kept_elems = (start / elem_bytes).min(u32::MAX as usize) as u32;
        return old_hw.min(kept_elems).max(new_top);
    }
    hw
}

fn decommit_above_warm(base: *mut u8, start: usize, end: usize, page: usize, warm_budget: &mut usize) {
    if end <= start {
        return;
    }
    let keep = (end - start).min((*warm_budget / page) * page);
    *warm_budget -= keep;
    decommit_span(base, start + keep, end);
}

fn decommit_span(base: *mut u8, start: usize, end: usize) {
    if end > start {
        // SAFETY: `start..end` holds whole reserved pages containing no live elements.
        unsafe { crate::heap::records::return_pages(base.add(start), end - start) };
    }
}

fn coalesce_sorted_intervals(mut raw: Vec<CoalescedInterval>) -> Vec<CoalescedInterval> {
    raw.sort_unstable_by_key(|&(start, end, _)| (start, end));
    let mut merged: Vec<CoalescedInterval> = Vec::with_capacity(raw.len());
    for (start, end, bucket) in raw {
        if let Some(last) = merged.last_mut()
            && last.1 == start
        {
            last.1 = end;
            last.2 = None;
        } else {
            debug_assert!(merged.last().is_none_or(|last| last.1 <= start));
            merged.push((start, end, bucket));
        }
    }
    merged
}

fn trim_top(intervals: &mut Vec<CoalescedInterval>, mut top: u32, floor: u32) -> u32 {
    while let Some(&(start, end, _)) = intervals.last() {
        if end != top || end <= floor {
            break;
        }
        if start >= floor {
            intervals.pop();
            top = start;
        } else {
            let tail = intervals.last_mut().expect("tail checked");
            tail.1 = floor;
            tail.2 = None;
            top = floor;
            break;
        }
    }
    top
}

fn push_free_interval_bucketed(free: &mut Vec<Vec<u32>>, mut start: u32, mut len: u32) {
    while len > 0 {
        let class = RunClass::of(len);
        let Some(mut bucket) = class.bucket else {
            break;
        };
        if RunClass::extent(bucket) > len as usize {
            bucket -= 1;
        }
        let extent = RunClass::extent(bucket) as u32;
        if free.len() <= bucket {
            free.resize_with(bucket + 1, Vec::new);
        }
        free[bucket].push(start);
        start += extent;
        len -= extent;
    }
}

/// A restored run must have space for the largest request its class admits.
pub(super) fn free_lists_fit(free: &[Vec<u32>], count: usize) -> bool {
    if free.len() > RunClass::bucket(MAX_CLASS) + 1
        || free.first().is_some_and(|list| !list.is_empty())
    {
        return false;
    }
    free.iter().enumerate().all(|(bucket, list)| {
        let extent = RunClass::extent(bucket);
        list.iter().all(|&index| {
            index != NO_PART
                && (index as usize)
                    .checked_add(extent)
                    .is_some_and(|end| end <= count)
        })
    })
}
