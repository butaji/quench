//! Storage shared by a lane's value, activation and header columns.

use super::super::{Activation, LANE_STACK_ACTIVATIONS, LANE_STACK_VALUES};
use crate::vm::site_table::storage;
use crate::Value;
use std::cell::Cell;
use std::mem::{align_of, size_of, MaybeUninit};
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::Arc;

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

#[repr(C)]
struct LaneLayout {
    values: [MaybeUninit<Value>; LANE_STACK_VALUES],
    activations: [MaybeUninit<Activation>; LANE_STACK_ACTIVATIONS],
    headers: HeaderColumns,
}

const _: () = assert!(crate::vm::site_table::MAPPING_GRANULE_BYTES.is_multiple_of(align_of::<LaneLayout>()));

pub(in crate::vm) struct LaneMapping {
    ptr: NonNull<u8>,
    size: usize,
}

impl LaneMapping {
    fn allocate(size: usize) -> Arc<Self> {
        Arc::new(Self { ptr: storage::map_zeroed(size), size })
    }
}

impl Drop for LaneMapping {
    fn drop(&mut self) {
        // SAFETY: the final Arc lease releases the whole mapping exactly once.
        unsafe { storage::unmap(self.ptr, self.size) };
    }
}

pub(in crate::vm) struct LanePart<T, const N: usize> {
    base: *mut T,
    owner: Arc<LaneMapping>,
}

impl<T, const N: usize> LanePart<T, N> {
    fn new(base: *mut [MaybeUninit<T>; N], owner: Arc<LaneMapping>) -> Self {
        Self { base: base.cast(), owner }
    }

    pub(in crate::vm) fn into_parts(self) -> (*mut T, Arc<LaneMapping>) {
        (self.base, self.owner)
    }
}

pub struct HeaderStorage {
    ptr: NonNull<HeaderColumns>,
    _owner: Arc<LaneMapping>,
}

impl HeaderStorage {
    pub(in crate::vm) fn for_lane() -> (Self, LanePart<Value, LANE_STACK_VALUES>, LanePart<Activation, LANE_STACK_ACTIVATIONS>) {
        let owner = LaneMapping::allocate(size_of::<LaneLayout>());
        let ptr = owner.ptr;
        let layout = ptr.cast::<LaneLayout>().as_ptr();
        // SAFETY: field projections are within the mapped C layout; the mapping granule
        // alignment covers every field, and no references to the full layout are formed.
        unsafe {
            let values = &raw mut (*layout).values;
            let activations = &raw mut (*layout).activations;
            let headers = &raw mut (*layout).headers;
            (
                Self { ptr: NonNull::new_unchecked(headers), _owner: Arc::clone(&owner) },
                LanePart::new(values, Arc::clone(&owner)),
                LanePart::new(activations, owner),
            )
        }
    }
}

impl Default for HeaderStorage {
    fn default() -> Self {
        let owner = LaneMapping::allocate(size_of::<HeaderColumns>());
        Self { ptr: owner.ptr.cast(), _owner: owner }
    }
}

impl Deref for HeaderStorage {
    type Target = HeaderColumns;
    #[inline]
    fn deref(&self) -> &HeaderColumns {
        // SAFETY: zeroed mapped storage is aligned and zero is valid for each Cell.
        unsafe { self.ptr.as_ref() }
    }
}

// SAFETY: HeaderStorage exposes only immutable header access; all mutable access is
// through cells. The Arc lease may be shared, but data regions remain disjoint.
unsafe impl Send for HeaderStorage {}
