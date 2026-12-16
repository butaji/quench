//! The one frame. Every depth reads and writes the same words in place, so moving between
//! depths never copies or translates a frame. A frame is a header followed by the block's
//! registers (the block type says how many and what they hold). A call pushes the callee's
//! frame right after the caller's registers on the same stack; a return pops back.
//!
//! The caller link is a distance, not an address, so a run of frames is position independent,
//! and a delimited run (one stack segment) is re-parented by rewriting one word.

use crate::kernel::abi::{Next, Word};

/// Header word: wrapping distance in bytes back to the caller's frame (0 for the outermost).
pub const CALLER: usize = 0;
/// Header word: where the caller continues (a [`Next`], [`Next::HOST`] for the outermost).
pub const CONTINUE: usize = 1;
/// Header word: the prompt tag this frame delimits (0 when it delimits nothing).
pub const PROMPT: usize = 2;
/// Words before register 0.
pub const HEADER_WORDS: usize = 3;

/// A typed view of a frame pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// The first word past this frame's `registers` registers: where a callee frame starts.
    ///
    /// # Safety
    /// The frame holds `registers` registers.
    #[inline(always)]
    pub unsafe fn end(self, registers: usize) -> *mut Word {
        // SAFETY: per the contract.
        unsafe { self.0.add(HEADER_WORDS + registers) }
    }

    /// Pushes a callee frame after this frame's `registers` registers, returning to `resume`.
    ///
    /// # Safety
    /// The stack has room for the callee's header and registers past this frame.
    #[inline(always)]
    pub unsafe fn push(self, registers: usize, resume: Next) -> Frame {
        // SAFETY: per the contract; the callee header lies right after this frame's registers.
        unsafe { self.link(self.end(registers), resume, 0) }
    }

    /// Writes a callee header at `at` (anywhere: this stack or another segment) that returns
    /// to this frame at `resume` and delimits prompt `tag` (0 = none). The caller link is a
    /// wrapping distance, so it also spans segments.
    ///
    /// # Safety
    /// `at` has room for the callee's header and registers.
    #[inline(always)]
    pub unsafe fn link(self, at: *mut Word, resume: Next, tag: Word) -> Frame {
        // SAFETY: per the contract.
        unsafe {
            *at.add(CALLER) = (at as Word).wrapping_sub(self.0 as Word);
            *at.add(CONTINUE) = resume_word(resume);
            *at.add(PROMPT) = tag;
            Frame(at)
        }
    }

    /// The caller's frame and where it continues.
    ///
    /// # Safety
    /// The header was written by a push or [`Frame::outermost`], and this is not the outermost.
    #[inline(always)]
    pub unsafe fn pop(self) -> (Frame, Next) {
        // SAFETY: per the contract.
        unsafe { (self.caller(), next_of(*self.0.add(CONTINUE))) }
    }

    /// The caller's frame.
    ///
    /// # Safety
    /// As [`Frame::pop`].
    #[inline(always)]
    pub unsafe fn caller(self) -> Frame {
        // SAFETY: per the contract.
        unsafe { Frame(self.0.wrapping_byte_sub(*self.0.add(CALLER) as usize)) }
    }

    /// True for the outermost frame (it has no caller).
    ///
    /// # Safety
    /// The header was written by a push or [`Frame::outermost`].
    #[inline(always)]
    pub unsafe fn is_outermost(self) -> bool {
        // SAFETY: per the contract.
        unsafe { *self.0.add(CALLER) == 0 }
    }

    /// The prompt tag this frame delimits (0 = none).
    ///
    /// # Safety
    /// As [`Frame::is_outermost`].
    #[inline(always)]
    pub unsafe fn prompt(self) -> Word {
        // SAFETY: per the contract.
        unsafe { *self.0.add(PROMPT) }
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
            *words.add(PROMPT) = 0;
            Frame(words)
        }
    }
}

#[inline(always)]
pub(crate) fn resume_word(next: Next) -> Word {
    // SAFETY: `Next` is a transparent u64.
    unsafe { core::mem::transmute::<Next, Word>(next) }
}

#[inline(always)]
pub(crate) fn next_of(word: Word) -> Next {
    // SAFETY: every `Next` bit pattern is valid.
    unsafe { core::mem::transmute::<Word, Next>(word) }
}
