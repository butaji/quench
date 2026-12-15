//! Interpreter frames: a frame on the frame stack is proven live by a `FrameHandle<Live>`. A push mints the handle of
//! the frame it pushed and returns it to its caller; a retire consumes the handle by value and pops the frame it names,
//! so a retired frame's handle cannot be used or retired again. `Live` is the only state a frame has here.

use std::marker::PhantomData;

/// The state of a frame on the frame stack. A handle of this state is the proof that the frame is live.
pub struct Live;

/// The stack position of a live frame. It is neither `Clone` nor `Copy`: retiring or saving the frame consumes it.
pub struct FrameHandle<L> {
    index: usize,
    life: PhantomData<L>,
}

/// A frame that left the live set for its coroutine, which captures the frame from the stack.
pub struct SavedFrame;

impl FrameHandle<Live> {
    /// The handle of the frame a push put at `index`; only a push mints it.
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

    /// The frame leaves the stack: its handle is consumed, and the top frame it names is popped.
    pub(in crate::vm) fn retire(self, frames: &mut Vec<Box<crate::vm::Frame>>) -> Box<crate::vm::Frame> {
        debug_assert_eq!(frames.len(), self.index + 1);
        frames.pop().expect("a live frame is on the stack")
    }

    /// The frame leaves the live set for its coroutine, which captures it from the stack.
    pub(in crate::vm) fn save(self) -> SavedFrame {
        SavedFrame
    }
}
