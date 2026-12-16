//! The one frame. Every depth reads and writes the same words in place, so moving between
//! depths never copies or translates a frame. A frame is a header followed by the block's
//! registers; a call pushes the callee's frame right after the caller's registers on the
//! same stack, and a return pops back to the caller's frame pointer kept in the header.

use crate::abi::{Next, Word};

/// Header word: the caller's frame pointer (null for the outermost frame).
pub const CALLER: usize = 0;
/// Header word: where the caller continues (a [`Next`], [`Next::HOST`] for the outermost).
pub const CONTINUE: usize = 1;
/// Words before register 0.
pub const HEADER_WORDS: usize = 2;

/// A typed view of a frame pointer.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub struct Frame(*mut Word);

impl Frame {
    /// # Safety
    /// `words` points at a frame header followed by the registers that will be accessed.
    #[inline(always)]
    pub const unsafe fn from_raw(words: *mut Word) -> Self {
        Self(words)
    }

    #[inline(always)]
    pub const fn raw(self) -> *mut Word {
        self.0
    }

    /// Register `index`.
    ///
    /// # Safety
    /// The frame holds at least `index + 1` registers.
    #[inline(always)]
    pub unsafe fn get(self, index: usize) -> Word {
        // SAFETY: per the contract.
        unsafe { *self.0.add(HEADER_WORDS + index) }
    }

    /// Writes register `index`.
    ///
    /// # Safety
    /// The frame holds at least `index + 1` registers.
    #[inline(always)]
    pub unsafe fn set(self, index: usize, value: Word) {
        // SAFETY: per the contract.
        unsafe { *self.0.add(HEADER_WORDS + index) = value }
    }

    /// Pushes a callee frame after this frame's `registers` registers, returning to `resume`.
    ///
    /// # Safety
    /// The stack has room for the callee's header and registers past this frame.
    #[inline(always)]
    pub unsafe fn push(self, registers: usize, resume: Next) -> Frame {
        // SAFETY: per the contract; the callee header lies right after this frame's registers.
        unsafe {
            let callee = self.0.add(HEADER_WORDS + registers);
            *callee.add(CALLER) = self.0 as Word;
            *callee.add(CONTINUE) = resume_word(resume);
            Frame(callee)
        }
    }

    /// The caller's frame and where it continues.
    ///
    /// # Safety
    /// The header was written by [`Frame::push`] or [`Frame::outermost`].
    #[inline(always)]
    pub unsafe fn pop(self) -> (Frame, Next) {
        // SAFETY: per the contract.
        unsafe {
            let caller = *self.0.add(CALLER) as *mut Word;
            (Frame(caller), next_of(*self.0.add(CONTINUE)))
        }
    }

    /// Writes the header of the outermost frame, which returns to the host.
    ///
    /// # Safety
    /// `words` has room for the header.
    pub unsafe fn outermost(words: *mut Word) -> Frame {
        // SAFETY: per the contract.
        unsafe {
            *words.add(CALLER) = 0;
            *words.add(CONTINUE) = resume_word(Next::HOST);
            Frame(words)
        }
    }
}

#[inline(always)]
fn resume_word(next: Next) -> Word {
    // SAFETY: `Next` is a transparent u64.
    unsafe { core::mem::transmute::<Next, Word>(next) }
}

#[inline(always)]
fn next_of(word: Word) -> Next {
    // SAFETY: every `Next` bit pattern is valid.
    unsafe { core::mem::transmute::<Word, Next>(word) }
}
