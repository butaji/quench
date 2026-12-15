//! Interpreter frames: a frame's lifecycle as a type. An activation mints a `FrameHandle<Live>` for the frame it
//! pushes; a retire consumes that handle, so a retired frame's handle cannot be used or retired again.

use std::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// A frame's life: `Live` while it is on the frame stack, `Retired` once it left it.
pub(in crate::vm) trait Life: sealed::Sealed {}

/// The frame is on the frame stack and may be run, read or retired.
pub(in crate::vm) struct Live;

/// The frame left the frame stack and went back to the pool.
pub(in crate::vm) struct Retired;

impl sealed::Sealed for Live {}
impl sealed::Sealed for Retired {}
impl Life for Live {}
impl Life for Retired {}

/// The stack position of a frame, in life `L`. Only an activation (`pushed`) and the frame on top of the stack
/// (`top_of`) mint a `Live` handle, and only `retire` makes a `Retired` one.
pub(in crate::vm) struct FrameHandle<L: Life> {
    index: usize,
    life: PhantomData<L>,
}

impl FrameHandle<Live> {
    /// The handle of the frame an activation pushed at `index`.
    pub(super) fn pushed(index: usize) -> Self {
        Self {
            index,
            life: PhantomData,
        }
    }

    /// The handle of the frame on top of a stack of `frames` frames, which must not be empty.
    pub(super) fn top_of(frames: usize) -> Self {
        Self::pushed(frames - 1)
    }

    /// The frame's index on the stack, read while it is live.
    pub(in crate::vm) fn index(&self) -> usize {
        self.index
    }

    /// The frame leaves the stack: its live handle is consumed.
    pub(super) fn retire(self) -> FrameHandle<Retired> {
        FrameHandle {
            index: self.index,
            life: PhantomData,
        }
    }
}
