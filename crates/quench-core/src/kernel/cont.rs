//! The one control operator, delimited continuations (one-shot), as printed code runs it: the
//! machine form of `eval`'s `reset` (a prompt frame) and `shift` (a capture).
//!
//! A prompt is a frame that starts its own stack segment. Everything run inside it, however
//! deep, lives on that segment. Capturing the prompt detaches the segment as a [`Cont`]: no
//! copy, the frames are already in the block-type layout. Resuming re-parents the segment's
//! first frame under the resumer (one header store) and jumps to where it stopped. A `Cont`
//! is consumed by `resume`, so one-shot use is a type fact. Exceptions abort to a prompt,
//! generators, coroutines and async capture and resume, deopt and tier switches capture at
//! a recovery point. Segments come back to a [`Stacks`] pool when their prompt returns.

use crate::kernel::abi::{Exit, Next, Word};
use crate::kernel::frame::{Frame, HEADER_WORDS};

/// Words in one stack segment.
pub const SEGMENT_WORDS: usize = 1 << 16;
/// Register of a prompt frame that carries a value across capture and resume (both ways).
pub const MAILBOX: usize = 0;
/// Registers of a prompt frame.
pub const PROMPT_REGISTERS: usize = MAILBOX + 1;

/// One stack segment.
pub struct Segment(Box<[Word]>);

impl Segment {
    fn base(&mut self) -> *mut Word {
        self.0.as_mut_ptr()
    }
}

/// A pool of stack segments, so delimiting does not allocate once warm.
#[derive(Default)]
pub struct Stacks {
    free: Vec<Segment>,
}

impl Stacks {
    /// A segment to run a prompt on.
    pub fn take(&mut self) -> Segment {
        self.free.pop().unwrap_or_else(|| Segment(vec![0; SEGMENT_WORDS].into_boxed_slice()))
    }

    /// A segment whose prompt returned (or whose continuation was dropped).
    pub fn give(&mut self, segment: Segment) {
        self.free.push(segment);
    }

    /// Segments waiting in the pool.
    pub fn len(&self) -> usize {
        self.free.len()
    }

    /// True when no segment waits in the pool.
    pub fn is_empty(&self) -> bool {
        self.free.is_empty()
    }
}

/// The rest of a delimited computation: its segment, the prompt frame at its base, and the
/// innermost frame with where it continues.
pub struct Cont {
    segment: Segment,
    prompt: Frame,
    frame: Frame,
    next: Next,
}

impl Cont {
    /// The continuation will never resume: every segment it holds (its own, and those of
    /// inner prompts it captured past) goes back to `stacks`.
    pub fn discard(self, stacks: &mut Stacks) {
        let Cont { segment, prompt, frame, .. } = self;
        let mut inner = frame;
        // SAFETY: the frames from `frame` up to `prompt` are the captured chain; every frame
        // in it with a prompt tag heads a segment taken from a pool by `delimit`.
        unsafe {
            while inner != prompt {
                if inner.prompt() != 0 {
                    stacks.give(segment_at(inner));
                }
                inner = inner.caller();
            }
        }
        stacks.give(segment);
    }
}

/// The segment headed by prompt frame `prompt`.
///
/// # Safety
/// `prompt` is the base of a segment of [`SEGMENT_WORDS`] words whose ownership was moved
/// into the frame chain by [`delimit`], and no one else reclaims it.
unsafe fn segment_at(prompt: Frame) -> Segment {
    // SAFETY: per the contract.
    unsafe { Segment(Box::from_raw(core::ptr::slice_from_raw_parts_mut(prompt.raw(), SEGMENT_WORDS))) }
}

/// Enters `body` inside a new prompt `tag` delimited on `segment`, as a call from `parent`
/// that continues at `resume`. Returns the prompt frame's exit; the segment is owned by the
/// running computation until it is captured or its prompt returns.
///
/// # Safety
/// `parent` is a live frame; `tag` is non-zero.
pub unsafe fn delimit(parent: Frame, resume: Next, tag: Word, body: Next, segment: Segment) -> Exit {
    let mut segment = segment;
    // SAFETY: the segment has room for the prompt frame; ownership moves into the frame chain.
    let prompt = unsafe { parent.link(segment.base(), resume, tag) };
    core::mem::forget(segment);
    Exit { frame: prompt.raw(), next: body }
}

/// Captures the computation from `frame` (continuing at `next`) up to the nearest prompt
/// `tag`, and returns it with the prompt's caller and where that caller continues.
///
/// # Safety
/// A frame delimiting `tag` encloses `frame`, created by [`delimit`] with a segment of
/// [`SEGMENT_WORDS`] words.
pub unsafe fn capture(frame: Frame, next: Next, tag: Word) -> (Cont, Frame, Next) {
    // SAFETY: per the contract the walk ends at the prompt frame before the outermost frame.
    unsafe {
        let mut prompt = frame;
        while prompt.prompt() != tag {
            prompt = prompt.caller();
        }
        let (caller, resume) = prompt.pop();
        (Cont { segment: segment_at(prompt), prompt, frame, next }, caller, resume)
    }
}

/// Resumes `cont` as a call from `parent` that continues at `resume`: one header store,
/// then a jump to where the continuation stopped.
///
/// # Safety
/// `parent` is a live frame.
pub unsafe fn resume(cont: Cont, parent: Frame, resume: Next) -> Exit {
    let Cont { segment, prompt, frame, next } = cont;
    // SAFETY: the prompt frame heads `segment`; relinking rewrites only its header.
    unsafe {
        let tag = prompt.prompt();
        parent.link(prompt.raw(), resume, tag);
    }
    core::mem::forget(segment);
    Exit { frame: frame.raw(), next }
}

/// The prompt frame `prompt` returned normally: its segment goes back to `stacks`, and the
/// caller continues.
///
/// # Safety
/// `prompt` was made by [`delimit`] or [`resume`] and nothing runs on its segment any more.
pub unsafe fn undelimit(prompt: Frame, stacks: &mut Stacks) -> Exit {
    // SAFETY: per the contract; the segment's ownership returns from the frame chain.
    unsafe {
        let (caller, next) = prompt.pop();
        stacks.give(segment_at(prompt));
        Exit { frame: caller.raw(), next }
    }
}

/// Words a prompt frame occupies before the body's first frame.
pub const PROMPT_FRAME_WORDS: usize = HEADER_WORDS + PROMPT_REGISTERS;
