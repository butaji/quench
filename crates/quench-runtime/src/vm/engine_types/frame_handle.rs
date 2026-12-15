//! The frame handle: a frame's lifecycle as a type. A `Frame<Live>` is the handle of a lane activation whose body runs.
//! `retire` consumes it into a `Frame<Retired>` when the body retires, and only the lens (`Frame::<Retired>::transfer`,
//! `frame_lens`) consumes that, into the `Frame<Live>` that resumes in the target code. Neither state is `Clone`, so a
//! live frame is transferred at most once and a retired one never resumes in its old code. The handle names an
//! activation by index; the storage stays the lane stack's.

use std::marker::PhantomData;

mod sealed {
    pub trait Sealed {}
}

/// A lifecycle state of a frame. Sealed: the states are `Live` and `Retired` alone.
pub trait FrameState: sealed::Sealed {}

/// The frame's body runs: its handle may retire.
#[derive(Debug)]
pub struct Live;

/// The frame's body retired: its handle resumes only through the lens.
#[derive(Debug)]
pub struct Retired;

impl sealed::Sealed for Live {}
impl sealed::Sealed for Retired {}
impl FrameState for Live {}
impl FrameState for Retired {}

/// The handle of the activation at `index` of the lane stack, in lifecycle state `S`. The handle is the frame's one
/// owner: it is neither `Clone` nor `Copy`, and every API that changes the frame's state takes it by value.
#[must_use = "a frame handle is the frame's one owner: retire it, or transfer it through the lens"]
pub struct Frame<S: FrameState> {
    index: usize,
    state: PhantomData<S>,
}

impl<S: FrameState> Frame<S> {
    /// The activation this handle names.
    pub fn index(&self) -> usize {
        self.index
    }
}

impl Frame<Live> {
    /// The live handle of the activation at `index`.
    pub fn live(index: usize) -> Self {
        Self { index, state: PhantomData }
    }

    /// The live handle of the innermost of `activations` activations, the one a body's leave runs in.
    pub fn innermost(activations: usize) -> Self {
        Self::live(activations.saturating_sub(1))
    }

    /// Retires the frame: its body has retired, so the handle leaves the code it ran in.
    pub fn retire(self) -> Frame<Retired> {
        Frame { index: self.index, state: PhantomData }
    }
}
