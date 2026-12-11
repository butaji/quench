//! A record space's address range: reserved on its first allocation, released with it.

use super::{HOLE_SPAN_FACTOR, OCCUPANCY_WORD_BITS, RECORDS_PER_BLOCK, RecordId, RecordSpace};
use std::alloc::Layout;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

/// The page size assumed where the system does not report one, which is also the alignment
/// every mapping has.
const PAGE_BYTES_FALLBACK: usize = 4096;
/// Each failed mapping retries with this fraction of the range it asked for.
const RESERVE_RETRY_DIVISOR: usize = 2;

/// Whether a record space has its address range: reserved on its first allocation, once;
/// a failed reservation is not retried.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Reservation {
    Unreserved,
    Reserved,
    Failed,
}

/// Maps the address range of `layout`, lazily backed. On Linux the mapping is `MAP_NORESERVE`, so
/// the kernel's overcommit heuristic does not charge the whole range against memory: only the
/// pages a block touches are backed. On other Unix targets anonymous mappings are demand-paged.
///
/// # Safety
/// `layout` is nonzero-sized, and the range is released only by `unmap_range` with the same layout.
#[cfg(unix)]
unsafe fn map_range(layout: Layout) -> Option<NonNull<u8>> {
    #[cfg(target_os = "linux")]
    let flags = libc::MAP_NORESERVE;
    #[cfg(not(target_os = "linux"))]
    let flags = 0;
    // SAFETY: an anonymous private mapping at an address nothing else names.
    let mapped = unsafe {
        quench_alloc::map_anonymous(layout.size(), libc::PROT_READ | libc::PROT_WRITE, flags)
    };
    if mapped == libc::MAP_FAILED {
        return None;
    }
    NonNull::new(mapped.cast())
}

/// # Safety
/// `base` and `layout` are the pair `map_range` returned.
#[cfg(unix)]
unsafe fn unmap_range(base: NonNull<u8>, layout: Layout) {
    // SAFETY: the pair names a mapping `map_range` made, which no reference still uses.
    unsafe { libc::munmap(base.as_ptr().cast(), layout.size()) };
}

/// The kernel's page size: `return_pages` ranges are whole pages of it.
#[cfg(unix)]
pub(super) fn page_bytes() -> usize {
    // SAFETY: `sysconf` reads a constant of the system.
    usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(PAGE_BYTES_FALLBACK)
}

#[cfg(not(unix))]
pub(super) fn page_bytes() -> usize {
    PAGE_BYTES_FALLBACK
}

/// Gives the pages of `[start, start + bytes)` back to the kernel (`MADV_DONTNEED` on Linux,
/// `MADV_FREE_REUSABLE` on macOS): they stay mapped and the next write faults them cleanly.
/// Elsewhere it does nothing, and the pages stay resident.
///
/// # Safety
/// `start` is page aligned, `bytes` is a multiple of the page size, and the range lies within a
/// mapping `map_range` made. It holds no live record: no reference into it may be used until a
/// record is written there again.
#[cfg(target_os = "linux")]
pub(super) unsafe fn return_pages(start: *mut u8, bytes: usize) {
    // SAFETY: the caller's contract names whole pages of this space's mapping, none of them live.
    unsafe { libc::madvise(start.cast(), bytes, libc::MADV_DONTNEED) };
}

/// # Safety
/// As `return_pages` (on macOS `MADV_FREE_REUSABLE` releases physical pages while keeping the map).
#[cfg(target_os = "macos")]
pub(super) unsafe fn return_pages(start: *mut u8, bytes: usize) {
    // SAFETY: the caller's contract names whole pages of this space's mapping, none of them live.
    unsafe { libc::madvise(start.cast(), bytes, libc::MADV_FREE_REUSABLE) };
}

/// # Safety
/// As `return_pages` (on this platform the call does nothing).
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(super) unsafe fn return_pages(_start: *mut u8, _bytes: usize) {}

/// # Safety
/// `layout` is nonzero-sized.
#[cfg(not(unix))]
unsafe fn map_range(layout: Layout) -> Option<NonNull<u8>> {
    // SAFETY: the layout is nonzero-sized (`ensure_reserved`), and `unmap_range` frees it.
    NonNull::new(unsafe { std::alloc::alloc(layout) })
}

/// # Safety
/// `base` and `layout` are the pair `map_range` returned.
#[cfg(not(unix))]
unsafe fn unmap_range(base: NonNull<u8>, layout: Layout) {
    // SAFETY: the pair names a block `map_range` allocated with this layout.
    unsafe { std::alloc::dealloc(base.as_ptr(), layout) };
}

/// A demand-paged vector backed by `map_range` so multi-megabyte metadata reservations never enter
/// the C heap (`DefaultMallocZone` on macOS) and keep stable addresses once reserved.
pub(super) struct MappedVec<T> {
    base: NonNull<T>,
    len: usize,
    capacity: usize,
}

impl<T> MappedVec<T> {
    pub(super) const fn new() -> Self {
        Self {
            base: NonNull::dangling(),
            len: 0,
            capacity: 0,
        }
    }

    #[cfg(test)]
    pub(super) fn capacity(&self) -> usize {
        self.capacity
    }

    pub(super) fn reserve_exact(&mut self, capacity: usize) {
        if capacity <= self.capacity {
            return;
        }
        let new_layout = Layout::array::<T>(capacity).expect("mapped vector capacity overflows");
        // SAFETY: `capacity > self.capacity >= 0` makes `new_layout` nonzero (when `size_of::<T>() > 0`).
        let mapped = unsafe { map_range(new_layout) }.expect("record block table mapping failed");
        if self.len > 0 {
            // SAFETY: `mapped` holds at least `self.len` elements and does not alias `self.base`.
            unsafe {
                std::ptr::copy_nonoverlapping(self.base.as_ptr(), mapped.as_ptr().cast(), self.len);
            }
        }
        if self.capacity > 0 {
            let old_layout = Layout::array::<T>(self.capacity).expect("old mapped layout valid");
            // SAFETY: `self.base` and `old_layout` came from `map_range`.
            unsafe { unmap_range(self.base.cast(), old_layout) };
        }
        self.base = mapped.cast();
        self.capacity = capacity;
    }

    pub(super) fn push(&mut self, value: T) {
        assert!(self.len < self.capacity, "mapped vector capacity exceeded");
        // SAFETY: `self.len < self.capacity` lies inside the mapped backing range.
        unsafe { self.base.as_ptr().add(self.len).write(value) };
        self.len += 1;
    }
}

impl<T> std::ops::Deref for MappedVec<T> {
    type Target = [T];

    #[inline(always)]
    fn deref(&self) -> &[T] {
        // SAFETY: `0..self.len` elements are initialized in `self.base`.
        unsafe { std::slice::from_raw_parts(self.base.as_ptr(), self.len) }
    }
}

impl<T> std::ops::DerefMut for MappedVec<T> {
    #[inline(always)]
    fn deref_mut(&mut self) -> &mut [T] {
        // SAFETY: `0..self.len` elements are initialized and `&mut self` grants exclusive access.
        unsafe { std::slice::from_raw_parts_mut(self.base.as_ptr(), self.len) }
    }
}

impl<'a, T> IntoIterator for &'a MappedVec<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut MappedVec<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

impl<T> Drop for MappedVec<T> {
    fn drop(&mut self) {
        if self.capacity == 0 {
            return;
        }
        if std::mem::needs_drop::<T>() && self.len > 0 {
            let live = std::ptr::slice_from_raw_parts_mut(self.base.as_ptr(), self.len);
            // SAFETY: `0..self.len` are initialized and dropped once here.
            unsafe { std::ptr::drop_in_place(live) };
        }
        let layout = Layout::array::<T>(self.capacity).expect("mapped vector layout was validated");
        // SAFETY: `self.base` and `layout` came from `map_range`.
        unsafe { unmap_range(self.base.cast(), layout) };
    }
}

// SAFETY: `MappedVec<T>` uniquely owns its backing range just like `Vec<T>`.
unsafe impl<T: Send> Send for MappedVec<T> {}
// SAFETY: shared references only expose `&[T]`.
unsafe impl<T: Sync> Sync for MappedVec<T> {}

/// The fewest records a space reserves where its whole range cannot be mapped: the prototype
/// link window (`staged::object_encoding::PROTO_RECORD_WINDOW`), which every space kept before
/// the spaces grew past it.
const MIN_RESERVED_RECORDS: usize = crate::staged::object_encoding::PROTO_RECORD_WINDOW;

impl<T, const CAPACITY: usize, const HOLE: usize> RecordSpace<T, CAPACITY, HOLE> {
    /// Whether `base` names its address range.
    #[inline(always)]
    pub(super) fn is_reserved(&self) -> bool {
        self.reservation == Reservation::Reserved
    }

    /// Reserves its address range on the first call; `false` where that failed.
    pub(super) fn ensure_reserved(&mut self) -> bool {
        match self.reservation {
            Reservation::Reserved => return true,
            Reservation::Failed => return false,
            Reservation::Unreserved => {}
        }
        // The mapping is page aligned, so it serves any record alignment up to a page.
        const { assert!(std::mem::align_of::<MaybeUninit<T>>() <= PAGE_BYTES_FALLBACK) };
        const { assert!(CAPACITY < u32::MAX as usize) };
        // The whole range where the address space allows it, else half of it, and so on down to
        // `MIN_RESERVED_RECORDS`: a process whose address space is limited (an address-space
        // rlimit, an instrumenting tool's own map) runs with smaller spaces rather than none.
        // A space with a hole (`HOLE`) keeps the ids past it, so it never maps less than them.
        let floor = CAPACITY.min(MIN_RESERVED_RECORDS.max(HOLE_SPAN_FACTOR * HOLE));
        let mut records = CAPACITY;
        let base = loop {
            let mapped = Layout::array::<MaybeUninit<T>>(records)
                .ok()
                // SAFETY: the layout is the nonzero record range; `Drop` releases it with the same layout.
                .and_then(|layout| unsafe { map_range(layout) });
            match mapped {
                Some(base) => break base,
                None if records > floor => records /= RESERVE_RETRY_DIVISOR,
                None => {
                    self.reservation = Reservation::Failed;
                    return false;
                }
            }
        };
        self.base = base.cast();
        self.reserved = records;
        self.reservation = Reservation::Reserved;
        // The block metadata never moves either: room for every block the range can hold
        // is taken now, as address space only, and a block's pages are touched when it is
        // made. A pointer into it (`native_mark_blocks`) stays valid for the space's life.
        self.blocks
            .reserve_exact(records.div_ceil(RECORDS_PER_BLOCK));
        true
    }
}

impl<T, const CAPACITY: usize, const HOLE: usize> Drop for RecordSpace<T, CAPACITY, HOLE> {
    fn drop(&mut self) {
        if !self.is_reserved() {
            return;
        }
        let layout = Layout::array::<MaybeUninit<T>>(self.reserved)
            .expect("record-space layout was validated at reservation");
        // The cursor's unallocated run is occupied but uninitialized: its ids are not dropped.
        let cursor = self.cursor;
        for (block_index, block) in self.blocks.iter().enumerate() {
            for (word_index, word) in block.occupied.iter().copied().enumerate() {
                let mut live = word;
                while live != 0 {
                    let bit = live.trailing_zeros() as usize;
                    let id = (block_index * RECORDS_PER_BLOCK
                        + word_index * OCCUPANCY_WORD_BITS
                        + bit) as RecordId;
                    if (cursor.next..cursor.limit).contains(&id) {
                        live &= live - 1;
                        continue;
                    }
                    // SAFETY: every set bit outside the cursor's unallocated run denotes exactly one initialized record.
                    unsafe {
                        self.base
                            .as_ptr()
                            .add(id as usize)
                            .as_mut()
                            .unwrap()
                            .assume_init_drop()
                    };
                    live &= live - 1;
                }
            }
        }
        // SAFETY: this range was mapped by `ensure_reserved` with this layout.
        unsafe { unmap_range(self.base.cast(), layout) };
    }
}
