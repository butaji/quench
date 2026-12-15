//! Interpreter frames: a frame on the frame stack is proven live by a `FrameHandle<Live>`. An activation mints the
//! handle for the frame it pushes, and a retire consumes it by value, so a retired frame's handle cannot be used or
//! retired again. `Live` is the only state a frame has here: a frame leaves the stack by consuming its handle.

use std::marker::PhantomData;

/// The state of a frame on the frame stack. A handle of this state is the proof that the frame is live.
pub struct Live;

/// The stack position of a live frame. It is neither `Clone` nor `Copy`: retiring the frame consumes it.
pub struct FrameHandle<L> {
    index: usize,
    life: PhantomData<L>,
}

impl FrameHandle<Live> {
    /// The handle of the frame an activation pushed at `index`.
    pub(in crate::vm) fn pushed(index: usize) -> Self {
        Self {
            index,
            life: PhantomData,
        }
    }

    /// The frame's index on the stack, read while it is live.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The frame leaves the stack: its live handle is consumed.
    pub fn retire(self) {}
}

impl crate::vm::Vm {
    /// The live handle of the innermost frame, which must be on the stack.
    pub fn innermost_live(&self) -> FrameHandle<Live> {
        assert!(!self.frames.is_empty(), "an innermost frame is on the stack");
        FrameHandle::pushed(self.frames.len() - 1)
    }

    /// The live handle of the frame at `index`, which must be on the stack. A frame a call pended or pushed is on it.
    pub fn live_frame(&self, index: usize) -> FrameHandle<Live> {
        assert!(index < self.frames.len(), "frame {index} is on the stack");
        FrameHandle::pushed(index)
    }
}
