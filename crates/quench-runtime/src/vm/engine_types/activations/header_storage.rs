//! One stable reservation for a lane's native frame columns and their binding.
//! All columns have the same lifetime and capacity. Untouched pages stay demand-zero.

use super::super::LANE_STACK_ACTIVATIONS;
use crate::vm::site_table::storage;
use std::cell::Cell;
use std::ptr::NonNull;

/// Only word cells may be added here. Emitted code holds their addresses across
/// Rust calls and updates the words through the same shared storage.
#[repr(C)]
pub struct HeaderColumns {
    /// The running body (`LaneMethod`) of each native header, by its total frame index (`body_table`).
    pub body_table: [Cell<usize>; LANE_STACK_ACTIVATIONS],
    /// The invalidation word's address (`EntryCell::invalidation`) of each native header's body, by its total
    /// frame index (`body_table`); zero where the header names none. A direct call's return reads the word the
    /// caller's entry names: nonzero once its body retired, so the call leaves the caller at its return.
    pub invalidation_table: [Cell<usize>; LANE_STACK_ACTIVATIONS],
    /// The descriptor (`DirectCallee`) of each native header, by its total frame index (`native_table`).
    pub native_table: [Cell<usize>; LANE_STACK_ACTIVATIONS],
    /// The admission bound emitted code checks native headers against (`JsStepDispatch::plain_depth_limit`):
    /// the activation limit while the frames are bound, else 0. Rust's frame
    /// changes void it (`frames_changed`), so emitted calls take the helper row until the next binding.
    pub plain_depth_limit: Cell<usize>,
    /// The frames below the plain headers, records and sealed alike (`frames_below_plain`), as of the last
    /// binding: emitted pushes index their tables by it plus the plain depth, which is `activation_count()`.
    pub frames_below: Cell<usize>,
    /// The total frame count emitted native pushes index their body and descriptor tables by
    /// (`JsStepDispatch::body_top`): `activation_count()` as of the last binding, then moved by emitted
    /// pushes and pops. Indexing by the total count, not the plain depth, keeps a record's push from
    /// reusing the entry of a frame it sealed (one-frame-one-call.md F5).
    pub body_top: Cell<usize>,
}

pub struct HeaderStorage(NonNull<HeaderColumns>);

impl Default for HeaderStorage {
    fn default() -> Self {
        Self(storage::map_zeroed(size_of::<HeaderColumns>()).cast())
    }
}

impl std::ops::Deref for HeaderStorage {
    type Target = HeaderColumns;

    #[inline]
    fn deref(&self) -> &HeaderColumns {
        // SAFETY: the mapping is word-aligned, exactly sized and zero is valid
        // for every Cell<usize>. Its lifetime covers this shared borrow.
        unsafe { self.0.as_ref() }
    }
}

impl Drop for HeaderStorage {
    fn drop(&mut self) {
        // SAFETY: this owner releases the entire reservation once, after the lane retires.
        unsafe { storage::unmap(self.0.cast(), size_of::<HeaderColumns>()) };
    }
}

// SAFETY: the reservation is exclusively owned and cannot be shared between threads.
unsafe impl Send for HeaderStorage {}
