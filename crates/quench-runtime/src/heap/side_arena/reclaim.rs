//! Coalescing, top-lowering, large-run reuse, and OS page return for `SideArena<T>`.

use super::*;

/// Minimum idle bucket vector capacity retained without shrinking after page return.
const FREE_BUCKET_KEEP_CAPACITY: usize = 64;
/// Per-arena minimum warm headroom kept committed across tail and interior freed runs.
const WARM_KEEP_BYTES: usize = 512 << 10;
/// Fraction of current arena footprint (`1 / WARM_SHARE_DIVISOR`) kept warm when larger than `WARM_KEEP_BYTES`.
const WARM_SHARE_DIVISOR: usize = 4;
/// Smallest freed interior span eligible for `MADV_DONTNEED`; smaller coalesced runs return to O(1) buckets.
const INTERIOR_DECOMMIT_MIN_BYTES: usize = 64 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FreeRun {
    pub(super) start: u32,
    pub(super) len: u32,
    pub(super) decommitted: bool,
}

#[derive(Clone, Copy)]
struct FreeInterval {
    start: u32,
    end: u32,
    orig_bucket: Option<usize>,
    decommitted: bool,
}

fn tail_decommit_start(top: u32, elem_bytes: usize, page: usize) -> usize {
    (top as usize)
        .saturating_mul(elem_bytes)
        .saturating_add(WARM_KEEP_BYTES)
        .next_multiple_of(page)
}

impl<T: Relocatable> SideArena<T> {
    /// Returns a reusable run (`>= extent`) from `free_large`, carving in place from the back so
    /// warm runs stay ahead of cold decommitted ones without vector churn.
    #[cold]
    pub(super) fn alloc_from_large(&self, extent: u32) -> Option<u32> {
        let mut large = self.free_large.borrow_mut();
        let position = if large.last().is_some_and(|run| run.len >= extent) {
            large.len() - 1
        } else {
            large.iter().rposition(|run| run.len >= extent)?
        };
        let run = &mut large[position];
        let start = run.start;
        run.start += extent;
        run.len -= extent;
        if run.len == 0 {
            large.remove(position);
            if large.is_empty() {
                self.has_large.set(false);
            }
        }
        Some(start)
    }

    /// Returns a run past `MAX_CLASS` to the arena: lowers `top` when contiguous, else stores it
    /// in `free_large`.
    pub(super) fn release_large(&self, start: u32, extent: u32) {
        if start + extent == self.top.get() {
            self.top.set(start);
        } else {
            self.free_large.borrow_mut().push(FreeRun {
                start,
                len: extent,
                decommitted: false,
            });
            self.has_large.set(true);
        }
    }

    /// Moves all runs held in `free_large` into exact snapshot free buckets before imaging.
    pub(super) fn flush_large_for_image(&self) {
        let mut large = self.free_large.borrow_mut();
        if large.is_empty() {
            return;
        }
        let mut free = self.free.borrow_mut();
        for run in large.drain(..) {
            let (mut start, mut len) = (run.start, run.len);
            while len > MAX_CLASS as u32 {
                let step = MAX_CLASS as u32;
                push_free_interval_bucketed(&mut free, start, step);
                start += step;
                len -= step;
            }
            push_free_interval_bucketed(&mut free, start, len);
        }
        self.has_large.set(false);
    }

    /// Coalesces freed runs, lowers `top` down to at most `floor_elems`, returns whole dead
    /// pages past the warm headroom to the OS via `MADV_DONTNEED`, and repopulates free lists.
    pub(in crate::heap) fn return_free_pages(&mut self, floor_elems: u32) {
        self.trim_released_pages(floor_elems, false);
    }

    /// Minor-GC trim: skips coalescing/sorting while released bytes fit the arena's warm headroom.
    pub(in crate::heap) fn return_minor_free_pages(&mut self, floor_elems: u32) {
        self.trim_released_pages(floor_elems, true);
    }

    fn trim_released_pages(&mut self, floor_elems: u32, minor: bool) {
        let top = self.top.get();
        let old_hw = *self.high_water.get_mut();
        let elem_bytes = size_of::<T>();
        let page = crate::heap::budget::page_bytes();
        let force_tail = !minor && has_hw_excess(old_hw, top, elem_bytes, page);
        let released_bytes =
            (*self.released_since_trim.get_mut() as usize).saturating_mul(elem_bytes);
        if !force_tail && released_bytes < trim_min_release(top, elem_bytes, page, minor) {
            return;
        }
        let mut intervals = self.take_coalesced_intervals();
        let new_top = trim_top(&mut intervals, top, floor_elems);
        let new_hw = self.decommit_freed_ranges(new_top, old_hw, &mut intervals);
        self.restore_coalesced_intervals(&intervals);
        self.top.set(new_top);
        *self.high_water.get_mut() = new_hw;
        *self.released_since_trim.get_mut() = 0;
    }

    fn take_coalesced_intervals(&mut self) -> Vec<FreeInterval> {
        let mut raw = Vec::new();
        for (bucket, list) in self.free.get_mut().iter_mut().enumerate() {
            let extent = RunClass::extent(bucket) as u32;
            for start in list.drain(..) {
                raw.push(FreeInterval {
                    start,
                    end: start + extent,
                    orig_bucket: Some(bucket),
                    decommitted: false,
                });
            }
        }
        for run in self.free_large.get_mut().drain(..) {
            raw.push(FreeInterval {
                start: run.start,
                end: run.start + run.len,
                orig_bucket: None,
                decommitted: run.decommitted,
            });
        }
        coalesce_sorted_intervals(raw)
    }

    fn decommit_freed_ranges(
        &self,
        new_top: u32,
        old_hw: u32,
        interior: &mut [FreeInterval],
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
        let mut warm_budget = ((new_top as usize).saturating_mul(elem_bytes) / WARM_SHARE_DIVISOR)
            .max(WARM_KEEP_BYTES);
        let new_hw = decommit_tail::<T>(base, new_top, old_hw, page, max_bytes, &mut warm_budget);
        for interval in interior.iter_mut().rev() {
            decommit_interior_run(base, interval, elem_bytes, page, max_bytes, &mut warm_budget);
        }
        new_hw
    }

    fn restore_coalesced_intervals(&mut self, intervals: &[FreeInterval]) {
        let elem_bytes = size_of::<T>();
        let free = self.free.get_mut();
        let large = self.free_large.get_mut();
        for &interval in intervals {
            let span = interval.end - interval.start;
            let bytes = (span as usize).saturating_mul(elem_bytes);
            if !interval.decommitted
                && (interval.orig_bucket.is_some() || bytes < INTERIOR_DECOMMIT_MIN_BYTES)
            {
                if let Some(bucket) = interval.orig_bucket {
                    free[bucket].push(interval.start);
                } else {
                    push_free_interval_bucketed(free, interval.start, span);
                }
            } else {
                large.push(FreeRun {
                    start: interval.start,
                    len: span,
                    decommitted: interval.decommitted,
                });
            }
        }
        // Cold decommitted runs sit at the front and warm runs at the back so `rposition` reuses warm first.
        large.sort_unstable_by_key(|run| !run.decommitted);
        self.has_large.set(!large.is_empty());
        for bucket in free.iter_mut() {
            if bucket.is_empty() && bucket.capacity() > FREE_BUCKET_KEEP_CAPACITY {
                bucket.shrink_to_fit();
            }
        }
    }
}

fn has_hw_excess(old_hw: u32, top: u32, elem_bytes: usize, page: usize) -> bool {
    old_hw > top
        && elem_bytes > 0
        && (old_hw as usize).saturating_mul(elem_bytes).next_multiple_of(page)
            > tail_decommit_start(top, elem_bytes, page)
}

fn trim_min_release(top: u32, elem_bytes: usize, page: usize, minor: bool) -> usize {
    let warm_share = (top as usize).saturating_mul(elem_bytes) / WARM_SHARE_DIVISOR;
    if minor {
        warm_share.max(crate::value_vec::FREE_PAGES_MIN_BYTES)
    } else {
        warm_share.min(INTERIOR_DECOMMIT_MIN_BYTES).max(page)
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
            has_large: Cell::new(false),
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

    fn return_minor_free_pages(&mut self, floor: u32) {
        SideArena::return_minor_free_pages(self, floor);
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

fn decommit_interior_run(
    base: *mut u8,
    interval: &mut FreeInterval,
    elem_bytes: usize,
    page: usize,
    max_bytes: usize,
    warm_budget: &mut usize,
) {
    if interval.decommitted {
        return;
    }
    let bytes = ((interval.end - interval.start) as usize).saturating_mul(elem_bytes);
    if bytes < INTERIOR_DECOMMIT_MIN_BYTES {
        return;
    }
    let start = (interval.start as usize).saturating_mul(elem_bytes).next_multiple_of(page);
    let end = (((interval.end as usize).saturating_mul(elem_bytes) / page) * page).min(max_bytes);
    if end <= start {
        return;
    }
    let span_bytes = end - start;
    if span_bytes <= *warm_budget {
        *warm_budget -= span_bytes;
    } else {
        decommit_span(base, start, end);
        interval.decommitted = true;
    }
}

fn decommit_span(base: *mut u8, start: usize, end: usize) {
    if end > start {
        // SAFETY: `start..end` holds whole reserved pages containing no live elements.
        unsafe { crate::heap::records::return_pages(base.add(start), end - start) };
    }
}

fn coalesce_sorted_intervals(mut raw: Vec<FreeInterval>) -> Vec<FreeInterval> {
    raw.sort_unstable_by_key(|interval| (interval.start, interval.end));
    let mut merged: Vec<FreeInterval> = Vec::with_capacity(raw.len());
    for item in raw {
        if let Some(last) = merged.last_mut()
            && last.end == item.start
        {
            last.end = item.end;
            last.orig_bucket = None;
            last.decommitted &= item.decommitted;
        } else {
            debug_assert!(merged.last().is_none_or(|last| last.end <= item.start));
            merged.push(item);
        }
    }
    merged
}

fn trim_top(intervals: &mut Vec<FreeInterval>, mut top: u32, floor: u32) -> u32 {
    while let Some(&interval) = intervals.last() {
        if interval.end != top || interval.end <= floor {
            break;
        }
        if interval.start >= floor {
            intervals.pop();
            top = interval.start;
        } else {
            let tail = intervals.last_mut().expect("tail checked");
            tail.end = floor;
            tail.orig_bucket = None;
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
