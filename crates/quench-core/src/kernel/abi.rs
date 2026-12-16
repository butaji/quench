//! The one calling convention. Every depth's code has the type [`Code`]; it receives the frame
//! it runs on and the [`Next`] it was entered at, and returns an [`Exit`]: the frame to run on
//! next and where to continue. `Exit` is two words, so it comes back in two registers.

use crate::kernel::run::Run;

/// One frame word. Values, header words and spilled state all share this width.
pub type Word = u64;

/// A block's index in its program's entry table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct BlockId(pub u32);

/// Where execution continues: a block and a resume point in it. Resume point 0 is the block's
/// entry; any other point is a recovery point that only the base depth (depth 0) accepts,
/// because a block ends at every call and so no continuation lands inside a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Next(u64);

impl Next {
    const PC_BITS: u32 = u32::BITS;
    const PC_MASK: u64 = (1 << Self::PC_BITS) - 1;

    /// Leave the executor: the run is over (the outermost frame returned or the host must act).
    pub const HOST: Self = Self(u64::MAX);

    /// Resume `block` at point `pc`.
    #[inline(always)]
    pub const fn at(block: BlockId, pc: u32) -> Self {
        Self(((block.0 as u64) << Self::PC_BITS) | pc as u64)
    }

    /// Enter `block` at its start.
    #[inline(always)]
    pub const fn enter(block: BlockId) -> Self {
        Self::at(block, 0)
    }

    #[inline(always)]
    pub const fn block(self) -> BlockId {
        BlockId((self.0 >> Self::PC_BITS) as u32)
    }

    #[inline(always)]
    pub const fn pc(self) -> u32 {
        (self.0 & Self::PC_MASK) as u32
    }

    #[inline(always)]
    pub const fn is_host(self) -> bool {
        self.0 == Self::HOST.0
    }

    /// True when this continues a block in the middle: a recovery from deeper code.
    #[inline(always)]
    pub const fn is_recovery(self) -> bool {
        !self.is_host() && self.pc() != 0
    }
}

/// What a code returns: the frame to run on next (the same one, a callee's, or the caller's)
/// and where to continue.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Exit {
    pub frame: *mut Word,
    pub next: Next,
}

/// The code of one block at one depth.
///
/// # Safety
/// `frame` points at a live frame laid out per [`crate::kernel::frame`], and `run` at the executor's
/// run context, both valid for the whole call.
pub type Code = unsafe extern "C" fn(frame: *mut Word, run: *const Run, at: Next) -> Exit;
