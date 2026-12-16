//! Native reads and writes of an environment's slots. Native code addresses a storage by its header's
//! address: an arena run's header is `base + id` words (`EnvironmentRuns::header_address`), and an
//! in-place storage's header is in its window's frame, so every storage is one `*const usize` that never
//! moves while it lives (the arena's base is fixed for its life). A link names its parent by run id, and
//! a reader that follows it takes the base once, from the heap.
//!
//! No function here keeps an address: a caller uses the result at once, before any collection or
//! mutation of the arena.

use super::{EnvironmentRun, EnvironmentRunHeader, EnvironmentRuns, ENVIRONMENT_RUN_HEADER_WORDS};
use crate::staged::environment_run_layout::ENVIRONMENT_RUN_SPARSE;
use crate::value::Value;

/// The header at `header`.
///
/// # Safety
/// `header` is a live storage's header (an arena run's or an in-place one), which no mutable borrow covers.
#[inline]
unsafe fn header_ref<'a>(header: *const usize) -> &'a EnvironmentRunHeader {
    // SAFETY: as the caller guarantees; a header's first words hold an `EnvironmentRunHeader`.
    unsafe { &*header.cast::<EnvironmentRunHeader>() }
}

/// The dense slots of the storage at `header`: the address of the first slot and the count, or `None`
/// for a sparse run.
///
/// # Safety
/// As `header_ref`; the returned address is used before the arena changes.
pub(crate) unsafe fn dense_values(header: *const usize) -> Option<(*const Value, usize)> {
    if header.is_null() {
        return None;
    }
    // SAFETY: as the caller guarantees.
    let storage = unsafe { header_ref(header) };
    if storage.flags & ENVIRONMENT_RUN_SPARSE != 0 {
        return None;
    }
    // SAFETY: a dense storage's header is followed by its `len` slot words in the same arena or frame.
    let values = unsafe { header.add(ENVIRONMENT_RUN_HEADER_WORDS) }.cast::<Value>();
    Some((values, storage.len as usize))
}

impl EnvironmentRuns {
    /// The header address of `run`: the storage native code and the engine hold for it. Valid until the
    /// run is released, as the arena's base is fixed for its life.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn header_address(&self, run: EnvironmentRun) -> *const usize {
        self.base().wrapping_add(run.raw() as usize).cast::<usize>()
    }

    /// The slot count of the storage at `header`, sparse or not (its header's `len`).
    ///
    /// # Safety
    /// `header` is a live storage's header, as `read_storage`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn storage_len(header: *const usize) -> usize {
        // SAFETY: as the caller guarantees.
        unsafe { header_ref(header) }.len as usize
    }

    /// The value of `slot` of the dense storage at `header`: `None` past the slots, at an internal
    /// marker, or for a sparse run (`staged::environment::concrete_dense_capture`).
    ///
    /// # Safety
    /// `header` is a live storage's header (`header_address`, or an in-place one).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn read_storage(header: *const usize, slot: u16) -> Option<Value> {
        // SAFETY: as the caller guarantees.
        let (values, len) = unsafe { dense_values(header) }?;
        // SAFETY: `values` addresses `len` live slots, read here only.
        unsafe { crate::staged::environment::concrete_dense_capture(values, len, slot) }
    }

    /// Writes `value` to the initialized `slot` of the dense storage at `header`, through a cache whose
    /// caller admitted the store and took its barrier (`staged::environment::concrete_dense_capture_store`).
    ///
    /// # Safety
    /// As `read_storage`, with exclusive access to the slot and the environment's write authorization
    /// and barrier satisfied.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn write_storage(header: *const usize, slot: usize, value: Value) -> Option<()> {
        // SAFETY: as the caller guarantees.
        let (values, len) = unsafe { dense_values(header) }?;
        // SAFETY: the caller's exclusive access and authorization, over the `len` slots.
        unsafe {
            crate::staged::environment::concrete_dense_capture_store(
                values.cast_mut(),
                len,
                u16::try_from(slot).ok()?,
                value,
            )
        }
        .then_some(())
    }

    /// The dense slots of the storage at `header` for a native read: their address and count, valid until
    /// the arena changes (`dense_values`).
    ///
    /// # Safety
    /// As `read_storage`.
    #[inline]
    pub unsafe fn native_storage_view(header: *const usize) -> Option<(*const Value, usize)> {
        // SAFETY: as the caller guarantees.
        unsafe { dense_values(header) }
    }

    /// The parent run `child` links to in collection `epoch`, where a link of that collection was
    /// recorded (`link`); `None` otherwise.
    ///
    /// # Safety
    /// `base` is the arena's base and `child` names a live run of it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn linked_parent(base: *const u64, child: EnvironmentRun, epoch: u64) -> Option<EnvironmentRun> {
        // SAFETY: as the caller guarantees.
        let header = unsafe { header_ref(base.add(child.raw() as usize).cast::<usize>()) };
        (header.epoch == epoch.wrapping_add(1) && header.parent_run != 0)
            .then(|| EnvironmentRun::from_raw(header.parent_run))
    }

    /// Records `parent` (the parent environment's record id) and its run `parent_run` as the link of
    /// `child` in collection `epoch`: a capture walk of this collection hops from `child` to `parent_run`.
    ///
    /// # Safety
    /// `base` is the arena's base; `child` and `parent_run` name live runs of it, and no slice of the
    /// arena is borrowed.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn link(
        base: *const u64,
        child: EnvironmentRun,
        parent: u32,
        parent_run: EnvironmentRun,
        epoch: u64,
    ) {
        // SAFETY: as the caller guarantees; the header is written whole, at its own word.
        let header = unsafe {
            &mut *base.cast_mut().add(child.raw() as usize).cast::<EnvironmentRunHeader>()
        };
        header.parent = parent;
        header.parent_run = parent_run.raw();
        header.epoch = epoch.wrapping_add(1);
    }
}
