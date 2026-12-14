//! The metadata budget: the one door every metadata table takes its address range through.
//!
//! A table kind has a byte cap (`TableKind::cap_bytes`). A table asks `MetadataBudget::reserve`
//! for `wanted` elements; the request is cut to the cap, then mapped `MAP_NORESERVE`, so it costs
//! address space alone. Pages are touched lazily: the kernel faults each one in on its first
//! write, and `Reserved::grow_to` only records how far a table has come, in whole pages. Nothing
//! here prefetches or populates a page.

use std::marker::PhantomData;
use std::ptr::NonNull;

/// The page size assumed where the system does not report one, which is also the alignment
/// every mapping has.
pub(crate) const PAGE_BYTES_FALLBACK: usize = 4096;
/// Each failed mapping retries with this fraction of the range it asked for.
const RESERVE_RETRY_DIVISOR: usize = 2;
/// The most address space one record family's range may reserve, on a 64-bit target: 1 TiB of
/// the 47-bit user space, virtual only (`MAP_NORESERVE`).
#[cfg(target_pointer_width = "64")]
const RECORD_SPACE_CAP_BYTES: usize = 1 << 40;
/// The same cap where `usize` is narrower: half the address space.
#[cfg(not(target_pointer_width = "64"))]
const RECORD_SPACE_CAP_BYTES: usize = usize::MAX / 2;
/// The typed-array directory: one word per page a `u32` slot names, `2^(32 - TYPED_PAGE_SHIFT)`
/// words of 8 bytes (`typed_view.rs`), that is 64 MiB of address space.
const TYPED_VIEW_DIRECTORY_CAP_BYTES: usize = 1 << 26;

/// The kinds of metadata table, each with its own byte cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableKind {
    /// One record family's range (`RecordSpace`): one per record type.
    RecordSpace,
    /// The typed-array view directory (`TypedViewTable`).
    TypedViewDirectory,
    /// A side arena of records' out-of-line parts (`side_arena::SideArena`).
    SideArena,
}

impl TableKind {
    /// The most address space a table of this kind may reserve.
    pub(crate) const fn cap_bytes(self) -> usize {
        match self {
            Self::RecordSpace => RECORD_SPACE_CAP_BYTES,
            Self::TypedViewDirectory => TYPED_VIEW_DIRECTORY_CAP_BYTES,
            Self::SideArena => RECORD_SPACE_CAP_BYTES,
        }
    }
}

/// The page size the kernel reports, which `grow_to` and the record pages count in.
#[cfg(target_os = "linux")]
pub(crate) fn page_bytes() -> usize {
    // SAFETY: `sysconf` reads a constant of the system.
    usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(PAGE_BYTES_FALLBACK)
}

/// The page size on platforms where the system does not report one.
#[cfg(not(target_os = "linux"))]
pub(crate) fn page_bytes() -> usize {
    PAGE_BYTES_FALLBACK
}

/// Maps `count` zeroed elements of `T`, lazily backed.
#[cfg(target_os = "linux")]
fn map_elements<T>(count: usize) -> Option<NonNull<T>> {
    // SAFETY: an anonymous private mapping at an address nothing else names; `MAP_NORESERVE`
    // keeps the kernel's overcommit heuristic from charging the whole range.
    let mapped = unsafe {
        quench_alloc::map_anonymous(
            count * size_of::<T>(),
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_NORESERVE,
        )
    };
    if mapped == libc::MAP_FAILED {
        return None;
    }
    NonNull::new(mapped.cast())
}

/// Maps `count` zeroed elements of `T`; elsewhere the global allocator stands in.
#[cfg(not(target_os = "linux"))]
fn map_elements<T>(count: usize) -> Option<NonNull<T>> {
    let layout = std::alloc::Layout::array::<T>(count).ok()?;
    // SAFETY: `reserve` asks for at least one element, so the layout is nonzero-sized.
    NonNull::new(unsafe { std::alloc::alloc_zeroed(layout) }.cast())
}

/// Releases a range `map_elements` made for `count` elements.
///
/// # Safety
/// `base` and `count` are the pair `map_elements` returned, and no reference into the range is
/// used afterwards.
#[cfg(target_os = "linux")]
unsafe fn unmap_elements<T>(base: NonNull<T>, count: usize) {
    // SAFETY: the pair names a mapping `map_elements` made.
    unsafe { libc::munmap(base.as_ptr().cast(), count * size_of::<T>()) };
}

/// Releases a range `map_elements` made for `count` elements.
///
/// # Safety
/// As the Linux `unmap_elements`.
#[cfg(not(target_os = "linux"))]
unsafe fn unmap_elements<T>(base: NonNull<T>, count: usize) {
    let layout = std::alloc::Layout::array::<T>(count).expect("validated when mapped");
    // SAFETY: the pair names a block `map_elements` allocated with this layout.
    unsafe { std::alloc::dealloc(base.as_ptr().cast(), layout) };
}

/// The one constructor of metadata tables. It holds no state: the caps are consts, and every
/// reservation is made here, so a table's size is bounded by its kind.
pub(crate) struct MetadataBudget;

impl MetadataBudget {
    /// Reserves a range for `wanted` elements of `T` in a table of `kind`. The request is cut to
    /// the kind's cap and halved while the system refuses it, but never below `floor` elements.
    /// `None` where even `floor` elements cannot be reserved.
    pub(crate) fn reserve<T>(kind: TableKind, wanted: usize, floor: usize) -> Option<Reserved<T>> {
        let fits = kind.cap_bytes() / size_of::<T>().max(1);
        let mut count = wanted.min(fits);
        if count == 0 || count < floor {
            return None;
        }
        loop {
            if let Some(base) = map_elements::<T>(count) {
                return Some(Reserved {
                    base,
                    capacity: count,
                    used: 0,
                    owns: PhantomData,
                });
            }
            if count <= floor {
                return None;
            }
            count /= RESERVE_RETRY_DIVISOR;
        }
    }
}

/// A table's address range: `capacity` elements of `T`, zeroed and untouched until written.
/// Dropping it unmaps the range, so the table that holds it owns its pages.
pub(crate) struct Reserved<T> {
    base: NonNull<T>,
    capacity: usize,
    /// The elements the table has grown to: whole pages, never past `capacity`.
    used: usize,
    owns: PhantomData<T>,
}

impl<T> Reserved<T> {
    /// The range's first element; valid for `capacity` elements.
    pub(crate) fn base(&self) -> NonNull<T> {
        self.base
    }

    /// The elements the range holds.
    pub(crate) fn capacity(&self) -> usize {
        self.capacity
    }

    /// Grows the table to hold `count` elements, rounded up to whole pages. This is bookkeeping
    /// only: the kernel faults each page in on its first write. `None` past the range.
    pub(crate) fn grow_to(&mut self, count: usize) -> Option<usize> {
        if count > self.capacity {
            return None;
        }
        let per_page = (page_bytes() / size_of::<T>().max(1)).max(1);
        let target = count.div_ceil(per_page).checked_mul(per_page)?;
        self.used = self.used.max(target.min(self.capacity));
        Some(self.used)
    }
}

impl<T> Drop for Reserved<T> {
    fn drop(&mut self) {
        // SAFETY: the pair is the one `reserve` mapped; the table dropped its references first.
        unsafe { unmap_elements(self.base, self.capacity) };
    }
}
