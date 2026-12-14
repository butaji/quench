//! Native reads and writes of an environment run, addressed by the arena's base and the run's id,
//! as element runs are (`staged::elements::run`). The base is the `Table::EnvironmentRuns` entry the
//! interpreter and the stencils hold; the run is a `u32` a record or a window holds.
//!
//! No function here keeps an address: a run's header and slots are found from the base each time,
//! and a caller uses the result at once, before any collection or mutation of the arena.

use super::{EnvironmentRun, EnvironmentRunHeader, EnvironmentRuns, ENVIRONMENT_RUN_HEADER_WORDS};
use crate::staged::environment_run_layout::ENVIRONMENT_RUN_SPARSE;
use crate::value::Value;

/// The header of `run` in the arena at `base`.
///
/// # Safety
/// `base` is the arena's base and `run` names a live run of it, which no mutable borrow covers.
unsafe fn header_at<'a>(base: *const u64, run: EnvironmentRun) -> &'a EnvironmentRunHeader {
    // SAFETY: as the caller guarantees; a run's first words hold a header.
    unsafe { &*base.add(run.raw() as usize).cast::<EnvironmentRunHeader>() }
}

/// The dense slots of `run` in the arena at `base`: the address of the first slot and the count, or
/// `None` for a sparse run.
///
/// # Safety
/// As `header_at`; the returned address is used before the arena changes.
pub(crate) unsafe fn dense_values(base: *const u64, run: EnvironmentRun) -> Option<(*const Value, usize)> {
    // SAFETY: as the caller guarantees.
    let header = unsafe { header_at(base, run) };
    if header.flags & ENVIRONMENT_RUN_SPARSE != 0 {
        return None;
    }
    // SAFETY: a dense run's header is followed by its `len` slot words in the same arena.
    let values = unsafe { base.add(run.raw() as usize + ENVIRONMENT_RUN_HEADER_WORDS) }.cast::<Value>();
    Some((values, header.len as usize))
}

impl EnvironmentRuns {
    /// The value of `slot` of the dense run `run` in the arena at `base`: `None` past the slots, at
    /// an internal marker, or for a sparse run (`staged::environment::concrete_dense_capture`).
    ///
    /// # Safety
    /// `base` is the arena's base and `run` names a live run of it.
    #[inline(always)]
    pub unsafe fn read_storage(base: *const u64, run: EnvironmentRun, slot: u16) -> Option<Value> {
        // SAFETY: as the caller guarantees.
        let (values, len) = unsafe { dense_values(base, run) }?;
        // SAFETY: `values` addresses `len` live slots, read here only.
        unsafe { crate::staged::environment::concrete_dense_capture(values, len, slot) }
    }

    /// Writes `value` to the initialized `slot` of the dense run `run`, through a cache whose caller
    /// admitted the store and took its barrier (`staged::environment::concrete_dense_capture_store`).
    ///
    /// # Safety
    /// As `read_storage`, with exclusive access to the slot and the environment's write authorization
    /// and barrier satisfied.
    #[inline(always)]
    pub unsafe fn write_storage(
        base: *const u64,
        run: EnvironmentRun,
        slot: usize,
        value: Value,
    ) -> Option<()> {
        // SAFETY: as the caller guarantees.
        let (values, len) = unsafe { dense_values(base, run) }?;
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

    /// The dense slots of `run` for a native read: their address and count, valid until the arena changes
    /// (`dense_values`).
    ///
    /// # Safety
    /// As `read_storage`.
    #[inline]
    pub unsafe fn native_storage_view(base: *const u64, run: EnvironmentRun) -> Option<(*const Value, usize)> {
        // SAFETY: as the caller guarantees.
        unsafe { dense_values(base, run) }
    }

    /// The parent run `run` links to in collection `epoch`, where a link of that collection was
    /// recorded (`link`); `None` otherwise.
    ///
    /// # Safety
    /// As `read_storage`.
    #[inline(always)]
    pub unsafe fn linked_parent(base: *const u64, run: EnvironmentRun, epoch: u64) -> Option<EnvironmentRun> {
        // SAFETY: as the caller guarantees.
        let header = unsafe { header_at(base, run) };
        (header.epoch == epoch.wrapping_add(1) && header.parent_run != 0)
            .then(|| EnvironmentRun::from_raw(header.parent_run))
    }

    /// Records `parent` (the parent environment's record id) and its run `parent_run` as the link of
    /// `child` in collection `epoch`: a capture walk of this collection hops from `child` to `parent_run`.
    ///
    /// # Safety
    /// `base` is the arena's base; `child` and `parent_run` name live runs of it, and no slice of the
    /// arena is borrowed.
    #[inline(always)]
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
